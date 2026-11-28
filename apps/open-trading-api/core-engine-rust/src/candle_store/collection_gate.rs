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
    collectors: usize,
    retirement_pending: bool,
    us_campaigns: HashMap<u64, Option<std::collections::BTreeSet<String>>>,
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
pub(crate) fn changed(root: &str) -> Arc<tokio::sync::Notify> {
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
    collector: bool,
}
pub(crate) fn writer(root: &str) -> Result<Writer> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(
        (!active.maintenance && !active.retirement_pending) || MAINTENANCE_ROOT.try_with(|r| r == &root).unwrap_or(false),
        "reimport_maintenance_busy"
    );
    active.writers += 1;
    Ok(Writer { root, collector: false })
}
impl Drop for Writer {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).unwrap();
        active.writers -= 1;
        if self.collector { active.collectors -= 1; }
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
        !active.maintenance && active.writers == 0 && active.total == 0 && active.us_campaigns.is_empty(),
        "reimport_writer_busy"
    );
    active.maintenance = true;
    active.retirement_pending = false;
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

// Durable admission latch: restart cannot silently reopen the writers. Existing
// collectors finish their current checkpoint; maintenance remains available.
fn pause_path(root: &str) -> PathBuf {
    PathBuf::from(root).join("candle-ingestion/collectors-paused.json")
}
pub(crate) fn paused(root: &str) -> bool {
    // Permission/read errors fail closed too.
    pause_path(root).try_exists().unwrap_or(true)
}
pub(crate) fn collector(root: &str) -> Result<Writer> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(!paused(&root) && !active.maintenance && !active.retirement_pending, "collectors_paused_or_maintenance");
    active.writers += 1;
    active.collectors += 1;
    Ok(Writer { root, collector: true })
}
pub(crate) fn control(root: &str, action: &str) -> Result<Value> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    match action {
        "drain" => {
            let path = pause_path(&root);
            crate::candle_wal::create_parent(&path)?;
            crate::backfill_util::write_atomic(&path, &serde_json::json!({"paused_at": Utc::now().to_rfc3339()}).to_string())?;
            active.changed.notify_waiters();
        }
        "resume" => {
            anyhow::ensure!(!active.maintenance && active.writers == 0 && active.total == 0 && active.us_campaigns.is_empty(), "collectors_not_drained");
            let path = pause_path(&root);
            if path.try_exists()? { std::fs::remove_file(&path)?; crate::backfill_util::sync_parent(&path)?; }
            active.changed.notify_waiters();
        }
        "status" => {},
        _ => anyhow::bail!("unknown collector action"),
    }
    Ok(serde_json::json!({"paused":paused(&root), "drained":paused(&root) && active.writers == 0 && active.total == 0 && active.us_campaigns.is_empty() && !active.maintenance,
        "writers":active.writers,"us_campaigns":active.us_campaigns.len(),"inflight":active.total,"maintenance":active.maintenance,"observed_at":Utc::now().to_rfc3339()}))
}
pub(crate) async fn get_handler(axum::extract::State(state): axum::extract::State<Arc<EngineState>>) -> axum::Json<Value> {
    let root = state.data_root.clone();
    axum::Json(tokio::task::spawn_blocking(move || control(&root, "status").expect("status is read only"))
        .await
        .expect("collector status task"))
}
pub(crate) async fn post_handler(
    axum::extract::State(state): axum::extract::State<Arc<EngineState>>,
    axum::extract::Path(action): axum::extract::Path<String>,
) -> std::result::Result<axum::Json<Value>, (axum::http::StatusCode, axum::Json<Value>)> {
    if !matches!(action.as_str(), "drain" | "resume") {
        return Err((axum::http::StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"error":"unknown collector action"}))));
    }
    let status = control(&state.data_root, &action).map_err(|e| (axum::http::StatusCode::CONFLICT, axum::Json(serde_json::json!({"error":e.to_string()}))))?;
    if action == "resume" { crate::candle_ingestion::spawn_worker(state); }
    Ok(axum::Json(status))
}

#[cfg(test)]
mod u10_tests {
    use super::*;
    #[tokio::test]
    async fn u10_drain_closes_admission_preserves_commit_and_requires_actual_drain() {
        let root = std::env::temp_dir().join(format!("u10-drain-{}", crate::candle_wal::tx_id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_str().unwrap();
        let collector = collector(root).unwrap();
        let slot = try_enter(root, "D", 1, 1).unwrap();
        let status = control(root, "drain").unwrap();
        assert_eq!(status["drained"], false);
        assert!(paused(root));
        assert!(super::collector(root).is_err());
        assert!(try_enter(root, "D", 1, 1).is_none());
        assert!(control(root, "resume").is_err());
        // Already admitted work may persist its final WAL/checkpoint.
        assert!(writer(root).is_ok());
        drop(slot);
        drop(collector);
        assert!(try_enter(root, "D", 1, 1).is_some(), "manual slots remain usable while automatic collector is paused");
        assert_eq!(control(root, "status").unwrap()["drained"], true);
        // Latch survives loss of process memory, but maintenance is still usable.
        ACTIVE.lock().unwrap().remove(&root_key(root));
        assert!(super::collector(root).is_err());
        let m = maintenance(root).unwrap();
        m.scope(async { assert!(writer(root).is_ok()); }).await;
        assert!(control(root, "resume").is_err());
        drop(m);
        assert_eq!(control(root, "resume").unwrap()["paused"], false);
        assert!(super::collector(root).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Long US campaigns register frozen membership separately from physical writers.
/// Unknown membership blocks US retirement until planning finishes. The same gate
/// serializes registration and maintenance, so a new run cannot slip past it.
pub(crate) struct UsCampaign { root: String, id: u64 }
pub(crate) fn us_campaign(root: &str, symbols: Option<std::collections::BTreeSet<String>>) -> Result<UsCampaign> {
    let root = root_key(root); let mut all = ACTIVE.lock().unwrap(); let a = all.entry(root.clone()).or_default();
    anyhow::ensure!(!a.maintenance && !a.retirement_pending && !paused(&root), "collectors_paused_or_maintenance");
    a.next_ticket += 1; let id = a.next_ticket; a.us_campaigns.insert(id, symbols); Ok(UsCampaign {root,id})
}
impl UsCampaign {
    pub(crate) fn freeze(&self, symbols: impl Iterator<Item=String>) {
        ACTIVE.lock().unwrap().get_mut(&self.root).unwrap().us_campaigns.insert(self.id, Some(symbols.collect()));
    }
}
impl Drop for UsCampaign { fn drop(&mut self) { ACTIVE.lock().unwrap().get_mut(&self.root).unwrap().us_campaigns.remove(&self.id); } }
pub(crate) fn retirement_maintenance(root: &str, market: crate::collection_targets::Market, symbol: &str) -> Result<Maintenance> {
    let root = root_key(root); let mut all = ACTIVE.lock().unwrap(); let a = all.entry(root.clone()).or_default();
    anyhow::ensure!(!a.maintenance && a.collectors == 0, "retirement_writer_busy");
    anyhow::ensure!(market == crate::collection_targets::Market::Kr || a.us_campaigns.values().all(|s| s.as_ref().is_some_and(|s| !s.contains(symbol))), "retirement_frozen_plan_contains_symbol");
    // Reserve the next gap: physical transactions drain before the next tick.
    a.retirement_pending = true;
    anyhow::ensure!(a.writers == 0 && a.total == 0, "retirement_transactions_draining");
    a.retirement_pending = false; a.maintenance = true; Ok(Maintenance {root})
}

pub(crate) fn cancel_retirement_request(root: &str) {
    ACTIVE.lock().unwrap().entry(root_key(root)).or_default().retirement_pending=false;
}

#[cfg(test)]
pub(crate) fn test_with_audit_map_locked<T>(inspect: impl FnOnce() -> T) -> T {
    let _guard = ACTIVE.lock().unwrap();
    inspect()
}

// Caller supplies the owner's already-canonical root. No disk/content read,
// queueing, or writer admission mutation occurs in an audit fence.
pub(crate) fn audit_allowed(root: &str) -> bool {
    ACTIVE.try_lock().is_ok_and(|all| all.get(root).is_none_or(|a| !a.maintenance && !a.retirement_pending))
}

pub(crate) fn audit_writer(root: &str) -> Result<Writer> {
    let mut all = ACTIVE.try_lock().map_err(|_| anyhow::anyhow!("audit admission busy"))?;
    let active = all.entry(root.to_owned()).or_default();
    anyhow::ensure!(!active.maintenance && !active.retirement_pending, "audit maintenance busy");
    active.writers += 1;
    Ok(Writer { root: root.to_owned(), collector: false })
}
