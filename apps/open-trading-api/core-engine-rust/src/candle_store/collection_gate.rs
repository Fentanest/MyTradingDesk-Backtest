//! MK-2 shared admission for updater, deep backfill and manual retry. The cap is
//! process-wide per store and per TR; no worker owns a private copy of capacity.
//! Zero health polls capabilities only (MK-1 execute can send after OAuth recovery).
use super::*;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Active {
    shutting_down: bool,
    shutdown: Arc<tokio::sync::Notify>,
    named_ops: BTreeMap<&'static str, usize>,
    writers: usize,
    collectors: usize,
    retirement_pending: bool,
    us_campaigns: HashMap<u64, Option<std::collections::BTreeSet<String>>>,
    maintenance: bool,
    auto_maintenance: Option<AutoMaintenanceState>,
    next_ticket: u64,
    changed: Arc<tokio::sync::Notify>,
    slots: TrSlotPool,
}

/// BT #165: automatic basis reimport asks for a bounded maintenance window while
/// collection continues. Only new admissions are held back; in-flight legs finish.
pub(crate) const MAINTENANCE_DRAIN_WAIT: Duration = Duration::from_secs(1_800);

#[derive(Clone, Debug)]
pub(crate) struct AutoMaintenanceSnapshot {
    pub since: String,
    pub reason: &'static str,
    pub targets: usize,
    pub applying: bool,
}

struct AutoMaintenanceState {
    since: String,
    reason: &'static str,
    targets: usize,
    applying: bool,
}

impl Active {
    fn auto_pending(&self) -> bool {
        // BT #165 B1: both waiting and applying remain closed to automatic
        // collectors until Maintenance::drop atomically clears the request.
        self.auto_maintenance.is_some()
    }
}
#[derive(Debug, thiserror::Error)]
#[error("core_engine_shutting_down")]
pub(crate) struct ShuttingDown;

static ACTIVE: LazyLock<Mutex<HashMap<String, Active>>> = LazyLock::new(Default::default);

/// Shared per-root FIFO slot pool state used by the US gate and both gate
/// notifiers. The candle gate owns its wider `Active` record.
#[derive(Default)]
pub(crate) struct SlotPoolState {
    pub(crate) pool: TrSlotPool,
    pub(crate) changed: Arc<tokio::sync::Notify>,
}

/// Notify wake primitive shared by both collection gates.
pub(crate) fn gate_changed<K: Eq + std::hash::Hash, V: Default>(
    active: &Mutex<HashMap<K, V>>,
    key: K,
    changed: impl FnOnce(&mut V) -> &mut Arc<tokio::sync::Notify>,
) -> Arc<tokio::sync::Notify> {
    let mut all = active.lock().unwrap();
    changed(all.entry(key).or_default()).clone()
}

/// Release an admitted TR slot and wake waiters.
pub(crate) fn release_pool_slot(
    pool: &mut TrSlotPool,
    changed: &Arc<tokio::sync::Notify>,
    tr: &'static str,
) {
    pool.release(tr);
    changed.notify_waiters();
}

#[cfg(test)]
static AUTO_MAINTENANCE_REQUESTS: LazyLock<Mutex<BTreeMap<String, usize>>> =
    LazyLock::new(Default::default);

#[cfg(test)]
pub(crate) fn auto_maintenance_request_count(root: &str) -> usize {
    AUTO_MAINTENANCE_REQUESTS
        .lock()
        .unwrap()
        .get(&root_key(root))
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) fn reset_auto_maintenance_request_count(root: &str) {
    AUTO_MAINTENANCE_REQUESTS
        .lock()
        .unwrap()
        .remove(&root_key(root));
}

/// KR/U S 공용 admission 상한. 두 스토어가 같은 환경변수와 같은 clamp 를 쓴다.
pub(crate) fn max_inflight_cap() -> usize {
    std::env::var("CANDLE_UPDATE_MAX_INFLIGHT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4)
        .clamp(1, 64)
}
pub(super) fn cap() -> usize {
    max_inflight_cap()
}

/// 루트 경로 정규화 — 두 스토어의 slot key 가 같은 형태를 갖게 한다.
pub(crate) fn canonical_root_path(root: &str) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| PathBuf::from(root))
}

/// FIFO TR slot pool. total·TR별 사용량·대기열을 한 곳에서 관리하므로 KR 과 US
/// collection gate 가 같은 순서·상한·해제 규칙을 쓴다. 락과 shutdown/maintenance
/// 같은 스토어별 상태는 호출자의 Active 가 소유한다.
#[derive(Default)]
pub(crate) struct TrSlotPool {
    total: usize,
    next_ticket: u64,
    queue: VecDeque<u64>,
    trs: HashMap<&'static str, usize>,
}

impl TrSlotPool {
    /// 대기열 끝에 티켓을 등록한다. 반환값은 취소·입장에 쓰는 티켓 id.
    pub(crate) fn enqueue(&mut self) -> u64 {
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.queue.push_back(ticket);
        ticket
    }

    /// 대기열 맨 앞 티켓만, 전역 상한과 TR별 상한 안에서 입장시킨다.
    /// `tr_limit: None` 은 TR별 제한 없음(기존 KR 대기 경로)이다.
    pub(crate) fn try_admit(
        &mut self,
        ticket: u64,
        tr: &'static str,
        total_limit: usize,
        tr_limit: Option<usize>,
    ) -> bool {
        let used = self.trs.get(tr).copied().unwrap_or(0);
        if self.queue.front() != Some(&ticket)
            || self.total >= total_limit
            || tr_limit.is_some_and(|limit| used >= limit)
        {
            return false;
        }
        self.queue.pop_front();
        self.total += 1;
        *self.trs.entry(tr).or_default() += 1;
        true
    }

    /// 입장한 슬롯을 반납한다.
    pub(crate) fn release(&mut self, tr: &'static str) {
        self.total -= 1;
        *self.trs.get_mut(tr).expect("admitted TR") -= 1;
    }

    /// 아직 입장하지 못한 티켓을 대기열에서 제거한다.
    pub(crate) fn cancel(&mut self, ticket: u64) {
        self.queue.retain(|queued| *queued != ticket);
    }

    pub(crate) fn inflight(&self) -> usize {
        self.total
    }
}

fn tr(period: &str) -> &'static str {
    if minute_ncnt(period).is_some() {
        "FHKST03010230"
    } else {
        "FHKST03010100"
    }
}
fn root_key(root: &str) -> String {
    canonical_root_path(root).to_string_lossy().into_owned()
}
pub(crate) struct Slot {
    root: String,
    tr: &'static str,
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("admitted store");
        release_pool_slot(&mut active.slots, &active.changed, self.tr);
    }
}
pub(crate) fn try_enter(root: &str, period: &str, healthy: usize, ceiling: usize) -> Option<Slot> {
    let root = root_key(root);
    let tr = tr(period);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    if active.shutting_down || active.maintenance || active.auto_pending() {
        return None;
    }
    let limit = healthy.min(ceiling);
    let ticket = active.slots.enqueue();
    if active.slots.try_admit(ticket, tr, limit, Some(limit)) {
        Some(Slot { root, tr })
    } else {
        active.slots.cancel(ticket);
        None
    }
}
pub(crate) fn changed(root: &str) -> Arc<tokio::sync::Notify> {
    gate_changed(&ACTIVE, root_key(root), |active| &mut active.changed)
}
pub(crate) fn begin_shutdown(root: &str) {
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root_key(root)).or_default();
    active.shutting_down = true;
    active.shutdown.notify_waiters();
    active.changed.notify_waiters();
}

pub(crate) fn is_shutting_down(root: &str) -> bool {
    ACTIVE.lock().unwrap().get(&root_key(root)).is_some_and(|a| a.shutting_down)
}

pub(crate) fn shutdown_notified(root: &str) -> Arc<tokio::sync::Notify> {
    ACTIVE.lock().unwrap().entry(root_key(root)).or_default().shutdown.clone()
}

pub(crate) async fn wait_for_shutdown(root: &str) {
    let shutdown = shutdown_notified(root);
    let notified = shutdown.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if !is_shutting_down(root) {
        notified.await;
    }
}

pub(crate) struct NamedWriter {
    root: String,
    kind: &'static str,
}

pub(crate) fn enter_named_writer(root: &str, kind: &'static str) -> Result<NamedWriter> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(!active.shutting_down, ShuttingDown);
    *active.named_ops.entry(kind).or_default() += 1;
    Ok(NamedWriter { root, kind })
}

impl Drop for NamedWriter {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("admitted store");
        let count = active.named_ops.get_mut(self.kind).expect("admitted operation");
        *count -= 1;
        if *count == 0 {
            active.named_ops.remove(self.kind);
        }
        active.changed.notify_waiters();
    }
}

#[derive(Debug, Default)]
pub(crate) struct ShutdownPending {
    writers: usize,
    collectors: usize,
    inflight: usize,
    us_campaigns: usize,
    maintenance: bool,
    named_ops: BTreeMap<&'static str, usize>,
}

impl ShutdownPending {
    fn drained(&self) -> bool {
        self.writers == 0 && !self.maintenance && self.inflight == 0
            && self.us_campaigns == 0 && self.named_ops.is_empty()
    }

    fn log(&self, phase: &str, started: Instant) {
        tracing::info!(phase, elapsed_ms = started.elapsed().as_millis(),
            writers = self.writers, collectors = self.collectors, inflight = self.inflight,
            us_campaigns = self.us_campaigns, maintenance = self.maintenance,
            named_ops = ?self.named_ops, "core-engine writer drain");
    }
}

pub(crate) fn active_summary(root: &str) -> ShutdownPending {
    ACTIVE.lock().unwrap().get(&root_key(root)).map_or_else(ShutdownPending::default, |a| {
        ShutdownPending {
            writers: a.writers,
            collectors: a.collectors,
            inflight: a.slots.inflight(),
            us_campaigns: a.us_campaigns.len(),
            maintenance: a.maintenance,
            named_ops: a.named_ops.clone(),
        }
    })
}

pub(crate) async fn wait_for_writers_drained(
    root: &str,
    timeout: Duration,
) -> std::result::Result<(), ShutdownPending> {
    let started = Instant::now();
    active_summary(root).log("start", started);
    let changed = changed(root);
    let finished = tokio::time::timeout(timeout, async {
        loop {
            let notified = changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let pending = active_summary(root);
            if pending.drained() {
                return pending;
            }
            notified.await;
        }
    }).await;
    match finished {
        Ok(pending) => {
            pending.log("complete", started);
            Ok(())
        }
        Err(_) => {
            let pending = active_summary(root);
            pending.log("timeout", started);
            Err(pending)
        }
    }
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
        let ticket = active.slots.enqueue();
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
        if active.shutting_down || active.maintenance || active.auto_pending() {
            return None;
        }
        if active
            .slots
            .try_admit(self.ticket, self.tr, healthy.min(ceiling), None)
        {
            active.changed.notify_waiters();
            Some(Slot {
                root: self.root.clone(),
                tr: self.tr,
            })
        } else {
            None
        }
    }
}
impl Drop for Waiter {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("queued store");
        active.slots.cancel(self.ticket);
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
        if is_shutting_down(&state.data_root) || deadline.is_some_and(|d| Instant::now() >= d) {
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

tokio::task_local! { static DEADLINE: Option<Instant>; }
pub(crate) async fn with_deadline<T>(
    deadline: impl Into<Option<Instant>>,
    future: impl Future<Output = T>,
) -> T {
    DEADLINE.scope(deadline.into(), future).await
}
pub(crate) fn deadline_or(fallback: Instant) -> Instant {
    DEADLINE.try_with(|d| d.unwrap_or(fallback)).unwrap_or(fallback)
}
pub(crate) fn current_deadline() -> Option<Instant> {
    DEADLINE.try_with(|d| *d).ok().flatten()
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
    let inside_maintenance = MAINTENANCE_ROOT.try_with(|r| r == &root).unwrap_or(false);
    anyhow::ensure!(!active.shutting_down || inside_maintenance, ShuttingDown);
    anyhow::ensure!(
        (!active.maintenance && !active.auto_pending() && !active.retirement_pending) || inside_maintenance,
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
    auto: bool,
}
pub(crate) fn maintenance(root: &str) -> Result<Maintenance> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(!active.shutting_down, ShuttingDown);
    // Manual/operator U10 has priority over an automatic drain request.
    if active
        .auto_maintenance
        .as_ref()
        .is_some_and(|state| !state.applying)
    {
        active.auto_maintenance = None;
        active.changed.notify_waiters();
    }
    anyhow::ensure!(
        !active.maintenance && active.writers == 0 && active.slots.inflight() == 0 && active.us_campaigns.is_empty(),
        "reimport_writer_busy"
    );
    active.maintenance = true;
    active.retirement_pending = false;
    Ok(Maintenance { root, auto: false })
}
impl Drop for Maintenance {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).unwrap();
        active.maintenance = false;
        if self.auto {
            active.auto_maintenance = None;
        }
        active.changed.notify_waiters();
    }
}

pub(crate) struct MaintenanceRequest {
    root: String,
    active: bool,
}
impl Drop for MaintenanceRequest {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut all = ACTIVE.lock().unwrap();
        if let Some(active) = all.get_mut(&self.root) {
            if active.auto_maintenance.as_ref().is_some_and(|state| !state.applying) {
                active.auto_maintenance = None;
                active.changed.notify_waiters();
            }
        }
    }
}
pub(crate) fn request_auto_maintenance(
    root: &str,
    since: String,
    reason: &'static str,
    targets: usize,
) -> Result<MaintenanceRequest> {
    let root = root_key(root);
    anyhow::ensure!(!paused(&root), "collectors_paused_or_maintenance");
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(!active.shutting_down, ShuttingDown);
    anyhow::ensure!(
        !active.maintenance && !active.auto_pending() && active.auto_maintenance.is_none() && !active.retirement_pending,
        "reimport_writer_busy"
    );
    active.auto_maintenance = Some(AutoMaintenanceState {
        since,
        reason,
        targets,
        applying: false,
    });
    #[cfg(test)]
    {
        *AUTO_MAINTENANCE_REQUESTS
            .lock()
            .unwrap()
            .entry(root.clone())
            .or_default() += 1;
    }
    active.changed.notify_waiters();
    Ok(MaintenanceRequest { root, active: true })
}
impl MaintenanceRequest {
    /// Drain to zero and acquire the existing maintenance exclusion atomically.
    pub(crate) fn try_acquire(&mut self) -> Result<Option<Maintenance>> {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("requested store");
        anyhow::ensure!(!active.shutting_down, ShuttingDown);
        if active.auto_maintenance.is_none()
            || active.maintenance
            || active.retirement_pending
            || active.writers != 0
            || active.slots.inflight() != 0
            || !active.us_campaigns.is_empty()
        {
            return Ok(None);
        }
        active.maintenance = true;
        active.retirement_pending = false;
        if let Some(state) = active.auto_maintenance.as_mut() {
            state.applying = true;
        }
        self.active = false;
        Ok(Some(Maintenance { root: self.root.clone(), auto: true }))
    }
}

pub(crate) fn auto_maintenance_snapshot(root: &str) -> Option<AutoMaintenanceSnapshot> {
    ACTIVE.lock().unwrap().get(&root_key(root)).and_then(|active| {
        active.auto_maintenance.as_ref().map(|state| AutoMaintenanceSnapshot {
            since: state.since.clone(),
            reason: state.reason,
            targets: state.targets,
            applying: state.applying,
        })
    })
}

/// Non-durable "maintenance requested by automatic basis reimport" latch.
pub(crate) fn maintenance_requested(root: &str) -> bool {
    ACTIVE.lock().unwrap().get(&root_key(root)).is_some_and(|active| {
        active.auto_maintenance.is_some()
    })
}

/// Operator pause and automatic maintenance request both stop automatic
/// collectors at their existing cooperative boundaries (manual operations keep
/// using `paused` alone where they intentionally bypass the pause latch).
pub(crate) fn automatic_collection_paused(root: &str) -> bool {
    paused(root) || maintenance_requested(root)
}

/// True when a manual maintenance (or queued retirement gap) already owns the
/// store, so an automatic request must step aside instead of preempting it.
pub(crate) fn maintenance_or_retirement_active(root: &str) -> bool {
    ACTIVE.lock().unwrap().get(&root_key(root)).is_some_and(|active| {
        active.maintenance || active.retirement_pending
    })
}

tokio::task_local! { static MAINTENANCE_ROOT: String; }
pub(crate) fn inside_maintenance(root: &str) -> bool {
    let root = root_key(root);
    MAINTENANCE_ROOT.try_with(|r| r == &root).unwrap_or(false)
}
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
/// BT #161: pre-spawn gate refusal status so a paused/maintenance/shutdown
/// gate is not reported to the operator as "already running".
pub(crate) fn gate_refusal(root: &str) -> Option<&'static str> {
    let root = root_key(root);
    let all = ACTIVE.lock().unwrap();
    let active = all.get(&root);
    if active.is_some_and(|a| a.shutting_down) {
        return Some("shutting_down");
    }
    if active.is_some_and(|a| a.maintenance || a.retirement_pending) || paused(&root) {
        return Some("collectors_paused");
    }
    None
}

pub(crate) fn collector(root: &str) -> Result<Writer> {
    let root = root_key(root);
    let mut all = ACTIVE.lock().unwrap();
    let active = all.entry(root.clone()).or_default();
    anyhow::ensure!(!active.shutting_down, ShuttingDown);
    anyhow::ensure!(
        !paused(&root) && !active.maintenance && !active.auto_pending() && !active.retirement_pending,
        "collectors_paused_or_maintenance"
    );
    active.writers += 1;
    active.collectors += 1;
    Ok(Writer { root, collector: true })
}
/// BT #158: state-only admission block shared with breaker retry wakeups.
/// Paused is file-backed and checked separately by the caller.
pub(super) fn admission_blocked(root: &str) -> bool {
    let root = root_key(root);
    let all = ACTIVE.lock().unwrap();
    all.get(&root).is_some_and(|active| {
        active.shutting_down || active.maintenance || active.retirement_pending
    })
}
pub(crate) fn control(root: &str, action: &str) -> Result<Value> {
    let root = root_key(root);
    let (writers, us_campaigns, inflight, maintenance) = {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.entry(root.clone()).or_default();
        anyhow::ensure!(action == "status" || !active.shutting_down, ShuttingDown);
        match action {
            "drain" => {
                let path = pause_path(&root);
                crate::candle_wal::create_parent(&path)?;
                crate::backfill_util::write_atomic(&path, &serde_json::json!({"paused_at": Utc::now().to_rfc3339()}).to_string())?;
                active.changed.notify_waiters();
            }
            "resume" => {
                anyhow::ensure!(!active.maintenance && active.writers == 0 && active.slots.inflight() == 0 && active.us_campaigns.is_empty(), "collectors_not_drained");
                let path = pause_path(&root);
                if path.try_exists()? { std::fs::remove_file(&path)?; crate::backfill_util::sync_parent(&path)?; }
                active.changed.notify_waiters();
            }
            "status" => {},
            _ => anyhow::bail!("unknown collector action"),
        }
        (active.writers, active.us_campaigns.len(), active.slots.inflight(), active.maintenance)
    };
    Ok(serde_json::json!({"paused":paused(&root), "drained":paused(&root) && writers == 0 && inflight == 0 && us_campaigns == 0 && !maintenance,
        "writers":writers,"us_campaigns":us_campaigns,"inflight":inflight,"maintenance":maintenance,
        "auto_basis_reimport_maintenance": crate::candle_store::basis_reimport::maintenance_status(&root),
        "observed_at":Utc::now().to_rfc3339()}))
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

    #[test]
    fn shutdown_tracks_trash_maintenance_waiting_for_targets_lock() {
        let root_dir = crate::test_temp::TestTempDir::new("trash-drain");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_str().unwrap();
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let targets_lock = crate::collection_targets::lock().unwrap();
        let (started, pending) = runtime.block_on(async {
            crate::candle_trash::spawn_maintenance(state);
            let started = tokio::time::timeout(Duration::from_secs(2), async {
                while active_summary(root).named_ops.is_empty() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            }).await;
            begin_shutdown(root);
            (started, wait_for_writers_drained(root, Duration::from_millis(20)).await)
        });
        drop(targets_lock);
        runtime.block_on(wait_for_writers_drained(root, Duration::from_secs(2))).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        started.expect("periodic maintenance should be tracked before acquiring the targets lock");
        assert_eq!(pending.unwrap_err().named_ops, BTreeMap::from([("trash_maintenance", 1)]));
    }

    #[test]
    fn tr_slot_pool_keeps_fifo_cap_and_per_tr_limits() {
        let mut pool = TrSlotPool::default();
        let a = pool.enqueue();
        let b = pool.enqueue();
        // 전역 상한: 1. 대기열 맨 앞만 입장한다.
        assert!(pool.try_admit(a, "A", 1, Some(1)));
        assert!(!pool.try_admit(b, "B", 1, Some(1)));
        assert_eq!(pool.inflight(), 1);
        // 반납하면 다음 대기자가 들어온다.
        pool.release("A");
        assert!(pool.try_admit(b, "B", 1, Some(1)));
        // TR별 상한.
        let c = pool.enqueue();
        pool.release("B");
        assert!(pool.try_admit(c, "A", 2, Some(1)));
        let d = pool.enqueue();
        assert!(!pool.try_admit(d, "A", 2, Some(1)), "같은 TR 상한 도달");
        pool.release("A");
        assert!(pool.try_admit(d, "A", 2, Some(1)));
        // 취소된 티켓은 대기열에서 빠져 다음 티켓이 맨 앞이 된다.
        let e = pool.enqueue();
        let f = pool.enqueue();
        pool.cancel(e);
        pool.release("A");
        assert!(pool.try_admit(f, "B", 2, Some(2)));
        assert_eq!(pool.inflight(), 1);
    }

    #[tokio::test]
    async fn bt165_pending_blocks_new_admissions_waits_writer_and_manual_priority() {
        let root_dir = crate::test_temp::TestTempDir::new("bt165-pending");
        let root = root_dir.to_str().unwrap();
        std::fs::create_dir_all(root).unwrap();
        let existing = writer(root).unwrap();
        let mut request =
            request_auto_maintenance(root, "2026-12-16T03:00:00Z".into(), "auto_basis_reimport", 2)
                .unwrap();
        let snapshot = auto_maintenance_snapshot(root).expect("pending snapshot");
        assert!(!snapshot.applying);
        assert_eq!(snapshot.targets, 2);
        assert!(writer(root).is_err(), "new writer refused while pending");
        assert!(collector(root).is_err(), "new collector refused while pending");
        assert!(us_campaign(root, None).is_err(), "new US campaign refused while pending");
        assert!(try_enter(root, "D", 1, 1).is_none(), "new slot refused while pending");
        assert!(request.try_acquire().unwrap().is_none(), "existing writer holds drain");
        drop(existing);
        let applied = request.try_acquire().unwrap().expect("drained -> maintenance");
        assert!(auto_maintenance_snapshot(root).unwrap().applying);
        assert!(writer(root).is_err(), "new writer refused while applying");
        assert!(collector(root).is_err(), "new collector refused while applying");
        assert!(us_campaign(root, None).is_err(), "new US campaign refused while applying");
        assert!(try_enter(root, "D", 1, 1).is_none(), "new slot refused while applying");
        assert!(maintenance_requested(root));
        assert!(automatic_collection_paused(root));
        assert!(maintenance(root).is_err(), "manual maintenance cannot preempt applying");
        assert!(auto_maintenance_snapshot(root).is_some(), "applying snapshot preserved");
        applied.sync_scope(|| assert!(writer(root).is_ok(), "maintenance scope may write"));
        let status = control(root, "status").unwrap();
        assert_eq!(status["auto_basis_reimport_maintenance"]["phase"], "applying");
        assert_eq!(status["auto_basis_reimport_maintenance"]["targets"], 2);
        assert_eq!(status["auto_basis_reimport_maintenance"]["reason"], "auto_basis_reimport");
        drop(applied);
        assert!(auto_maintenance_snapshot(root).is_none());
        assert!(writer(root).is_ok(), "marker released after drop");

        // Operator pause/retirement are not preempted by an automatic request.
        control(root, "drain").unwrap();
        assert!(request_auto_maintenance(root, "2026-12-16T03:00:00Z".into(), "auto_basis_reimport", 1).is_err());
        control(root, "resume").unwrap();

        // Manual U10 has priority: maintenance() cancels the automatic request.
        let existing = writer(root).unwrap();
        let mut request =
            request_auto_maintenance(root, "2026-12-16T03:00:00Z".into(), "auto_basis_reimport", 1)
                .unwrap();
        assert!(maintenance(root).is_err(), "manual still needs actual drain");
        assert!(auto_maintenance_snapshot(root).is_none(), "manual call cancels automatic request");
        assert!(request.try_acquire().unwrap().is_none());
        drop(existing);
        let manual = maintenance(root).unwrap();
        assert!(auto_maintenance_snapshot(root).is_none());
        drop(manual);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn u10_drain_closes_admission_preserves_commit_and_requires_actual_drain() {
        let root_dir = crate::test_temp::TestTempDir::new("u10-drain");
        let root = root_dir.to_path_buf();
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
    anyhow::ensure!(!a.shutting_down, ShuttingDown);
    anyhow::ensure!(
        !a.maintenance && !a.auto_pending() && !a.retirement_pending && !paused(&root),
        "collectors_paused_or_maintenance"
    );
    a.next_ticket += 1; let id = a.next_ticket; a.us_campaigns.insert(id, symbols); Ok(UsCampaign {root,id})
}
impl UsCampaign {
    pub(crate) fn freeze(&self, symbols: impl Iterator<Item=String>) {
        ACTIVE.lock().unwrap().get_mut(&self.root).unwrap().us_campaigns.insert(self.id, Some(symbols.collect()));
    }
}
impl Drop for UsCampaign {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let active = all.get_mut(&self.root).expect("admitted store");
        active.us_campaigns.remove(&self.id);
        active.changed.notify_waiters();
    }
}
pub(crate) fn retirement_maintenance(root: &str, market: crate::collection_targets::Market, symbol: &str) -> Result<Maintenance> {
    let root = root_key(root); let mut all = ACTIVE.lock().unwrap(); let a = all.entry(root.clone()).or_default();
    anyhow::ensure!(!a.shutting_down, ShuttingDown);
    anyhow::ensure!(!a.maintenance && a.collectors == 0, "retirement_writer_busy");
    anyhow::ensure!(market == crate::collection_targets::Market::Kr || a.us_campaigns.values().all(|s| s.as_ref().is_some_and(|s| !s.contains(symbol))), "retirement_frozen_plan_contains_symbol");
    // Reserve the next gap: physical transactions drain before the next tick.
    a.retirement_pending = true;
    anyhow::ensure!(a.writers == 0 && a.slots.inflight() == 0, "retirement_transactions_draining");
    a.retirement_pending = false; a.maintenance = true; Ok(Maintenance {root, auto: false})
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
    anyhow::ensure!(!active.shutting_down, ShuttingDown);
    anyhow::ensure!(!active.maintenance && !active.retirement_pending, "audit maintenance busy");
    active.writers += 1;
    Ok(Writer { root: root.to_owned(), collector: false })
}
