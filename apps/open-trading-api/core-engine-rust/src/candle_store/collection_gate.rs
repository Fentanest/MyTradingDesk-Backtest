//! MK-2 shared admission for updater, deep backfill and manual retry. The cap is
//! process-wide per store and per TR; no worker owns a private copy of capacity.
//! Zero health polls capabilities only (MK-1 execute can send after OAuth recovery).
use super::*;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Active {
    total: usize,
    writers: usize,
    maintenance: bool,
    next_ticket: u64,
    waiters: VecDeque<u64>,
    changed: Arc<tokio::sync::Notify>,
    trs: HashMap<&'static str, usize>,
}
static ACTIVE: LazyLock<Mutex<HashMap<String, Active>>> = LazyLock::new(Default::default);
pub(super) fn cap() -> usize {
    std::env::var("CANDLE_UPDATE_MAX_INFLIGHT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4)
        .clamp(1, 64)
}
fn tr(period: &str) -> &'static str {
    if minute_ncnt(period).is_some() {
        "FHKST03010230"
    } else {
        "FHKST03010100"
    }
}
fn root_key(root: &str) -> String {
    std::fs::canonicalize(root)
        .unwrap_or_else(|_| PathBuf::from(root))
        .to_string_lossy()
        .into_owned()
}
pub(crate) struct Slot {
    root: String,
    tr: &'static str,
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("admitted store");
        active.total -= 1;
        *active.trs.get_mut(self.tr).expect("admitted TR") -= 1;
        active.changed.notify_waiters();
    }
}
pub(crate) fn try_enter(root: &str, period: &str, healthy: usize, ceiling: usize) -> Option<Slot> {
    let root = root_key(root);
    let tr = tr(period);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    let used = active.trs.get(tr).copied().unwrap_or(0);
    if active.maintenance
        || !active.waiters.is_empty()
        || active.total >= healthy.min(ceiling)
        || used >= healthy.min(ceiling)
    {
        return None;
    }
    active.total += 1;
    *active.trs.entry(tr).or_default() += 1;
    Some(Slot { root, tr })
}
pub(super) fn changed(root: &str) -> Arc<tokio::sync::Notify> {
    ACTIVE
        .lock()
        .unwrap()
        .entry(root_key(root))
        .or_default()
        .changed
        .clone()
}
// Cancellation removes the ticket too, so a timed-out consumer cannot pin the
// queue. Opportunistic campaign admissions yield to every already queued caller.
pub(super) struct Waiter {
    root: String,
    ticket: u64,
    tr: &'static str,
    changed: Arc<tokio::sync::Notify>,
}
impl Waiter {
    pub(super) fn new(root: &str, period: &str) -> Self {
        let root = root_key(root);
        let mut all = ACTIVE.lock().unwrap();
        let active = all.entry(root.clone()).or_default();
        active.next_ticket += 1;
        let ticket = active.next_ticket;
        active.waiters.push_back(ticket);
        Self {
            root,
            ticket,
            tr: tr(period),
            changed: active.changed.clone(),
        }
    }
    pub(crate) fn try_enter(&self, healthy: usize, ceiling: usize) -> Option<Slot> {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("queued store");
        if active.maintenance
            || active.waiters.front() != Some(&self.ticket)
            || active.total >= healthy.min(ceiling)
        {
            return None;
        }
        active.waiters.pop_front();
        active.total += 1;
        *active.trs.entry(self.tr).or_default() += 1;
        active.changed.notify_waiters();
        Some(Slot {
            root: self.root.clone(),
            tr: self.tr,
        })
    }
}
impl Drop for Waiter {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("queued store");
        active.waiters.retain(|t| *t != self.ticket);
        active.changed.notify_waiters();
    }
}
pub(crate) async fn enter(
    state: &EngineState,
    period: &str,
    deadline: Option<Instant>,
) -> Option<Slot> {
    let waiter = Waiter::new(&state.data_root, period);
    loop {
        // Register before inspecting capacity, avoiding a lost release wakeup.
        let notified = waiter.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return None;
        }
        let healthy = cap(); // KIS pool enforces numbered-key capacity in gateway.
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return None;
        }
        if let Some(slot) = waiter.try_enter(healthy, cap()) {
            return Some(slot);
        }
        // The coordinator has no push subscription. TTL expiry is the bounded
        // health-change wakeup; slot release wakes immediately through Notify.
        let refresh = Duration::from_secs(1);
        let wait = deadline
            .map(|d| d.saturating_duration_since(Instant::now()).min(refresh))
            .unwrap_or(refresh);
        tokio::select! {
            _ = &mut notified => {},
            _ = tokio::time::sleep(wait) => {},
        }
    }
}
/// Separate from the merge lock: held over read/fetch/rebase/commit, so two
/// consumers of the same physical series cannot race stale pre-fetch decisions.
pub(crate) fn coordinate_lock(
    root: &str,
    venue: &str,
    period: &str,
    code: &str,
) -> Arc<tokio::sync::Mutex<()>> {
    let path = csv_path(&root_key(root), venue, period, code).with_extension("collection-lock");
    crate::backfill_util::file_lock(&path)
}

tokio::task_local! { static DEADLINE: Instant; }
pub(crate) async fn with_deadline<T>(deadline: Instant, future: impl Future<Output = T>) -> T {
    DEADLINE.scope(deadline, future).await
}
pub(crate) fn deadline_or(fallback: Instant) -> Instant {
    DEADLINE.try_with(|d| *d).unwrap_or(fallback)
}

// F3: the existing root admission owns maintenance too. Refuse rather than
// wait on a campaign holding stale checkpoints. A successful guard proves drain.
pub(crate) struct Writer {
    root: String,
}
pub(crate) fn writer(root: &str) -> Result<Writer> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(
        !active.maintenance || MAINTENANCE_ROOT.try_with(|r| r == &root).unwrap_or(false),
        "reimport_maintenance_busy"
    );
    active.writers += 1;
    Ok(Writer { root })
}
impl Drop for Writer {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).unwrap();
        active.writers -= 1;
        active.changed.notify_waiters();
    }
}
pub(crate) struct Maintenance {
    root: String,
}
pub(crate) fn maintenance(root: &str) -> Result<Maintenance> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(
        !active.maintenance && active.writers == 0 && active.total == 0,
        "reimport_writer_busy"
    );
    active.maintenance = true;
    Ok(Maintenance { root })
}
impl Drop for Maintenance {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).unwrap();
        active.maintenance = false;
        active.changed.notify_waiters();
    }
}

tokio::task_local! { static MAINTENANCE_ROOT: String; }
impl Maintenance {
    pub(crate) async fn scope<T>(&self, future: impl Future<Output = T>) -> T {
        MAINTENANCE_ROOT.scope(self.root.clone(), future).await
    }
    pub(crate) fn sync_scope<T>(&self, f: impl FnOnce() -> T) -> T {
        MAINTENANCE_ROOT.sync_scope(self.root.clone(), f)
    }
}
