//! CAL-0k: one FIFO capacity pool for daily/period campaigns, daily retry and UC-3.
//! The coordinator remains the only authority for physical TR/key pacing.
use super::*;
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

#[derive(Debug, thiserror::Error)]
#[error("collectors_paused")]
pub(super) struct CollectorsPaused;

#[derive(Default)]
struct Active {
    total: usize,
    next: u64,
    queue: VecDeque<u64>,
    trs: HashMap<&'static str, usize>,
}
static ACTIVE: LazyLock<Mutex<HashMap<PathBuf, Active>>> = LazyLock::new(Default::default);
pub(super) fn cap() -> usize {
    std::env::var("CANDLE_UPDATE_MAX_INFLIGHT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4)
        .clamp(1, 64)
}
pub(super) struct Ticket {
    root: PathBuf,
    id: u64,
    tr: &'static str,
}
pub(super) struct Slot {
    root: PathBuf,
    tr: &'static str,
}
impl Ticket {
    pub(super) fn new(root: &str, period: &str) -> Self {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| PathBuf::from(root));
        let mut all = ACTIVE.lock().unwrap();
        let active = all.entry(root.clone()).or_default();
        active.next += 1;
        active.queue.push_back(active.next);
        Self {
            root,
            id: active.next,
            tr: collection_tr(period),
        }
    }
    pub(super) fn enter(&self, healthy: usize) -> Option<Slot> {
        let mut all = ACTIVE.lock().unwrap();
        let a = all.get_mut(&self.root).unwrap();
        if crate::candle_store::collection_gate::paused(&self.root.to_string_lossy()) { return None; }
        if a.queue.front() != Some(&self.id)
            || a.total >= cap()
            || a.trs.get(self.tr).copied().unwrap_or(0) >= healthy.min(cap())
        {
            return None;
        }
        a.queue.pop_front();
        a.total += 1;
        *a.trs.entry(self.tr).or_default() += 1;
        Some(Slot {
            root: self.root.clone(),
            tr: self.tr,
        })
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        ACTIVE
            .lock()
            .unwrap()
            .get_mut(&self.root)
            .unwrap()
            .queue
            .retain(|id| *id != self.id);
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let a = all.get_mut(&self.root).unwrap();
        a.total -= 1;
        *a.trs.get_mut(self.tr).unwrap() -= 1;
    }
}
tokio::task_local! { static ADMITTED: (); static DEADLINE: Option<std::time::Instant>; }
pub(super) async fn with_deadline<T>(
    deadline: Option<std::time::Instant>,
    future: impl std::future::Future<Output = T>,
) -> T {
    DEADLINE.scope(deadline, future).await
}
pub(super) async fn scope<T>(future: impl std::future::Future<Output = T>) -> T {
    ADMITTED.scope((), future).await
}
pub(super) async fn enter(state: &EngineState, period: &str) -> Result<Option<Slot>> {
    if ADMITTED.try_with(|_| ()).is_ok() {
        return Ok(None);
    }
    let ticket = Ticket::new(&state.data_root, period);
    let deadline = DEADLINE
        .try_with(|d| *d)
        .ok()
        .flatten()
        .unwrap_or_else(|| std::time::Instant::now() + backfill_leg_budget(period).0);
    loop {
        if crate::candle_store::collection_gate::paused(&state.data_root) {
            return Err(CollectorsPaused.into());
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "collection_window_exceeded"
        );
        let healthy = match state.ls_auth.as_ref() {
            Some(ls) => ls.healthy_collection_keys(collection_tr(period)).await,
            None => 0,
        };
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "collection_window_exceeded"
        );
        if let Some(slot) = ticket.enter(healthy) {
            return Ok(Some(slot));
        }
        tokio::time::sleep(
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .min(std::time::Duration::from_secs(1)),
        )
        .await;
    }
}
pub(super) fn coordinate(root: &str, leg: &UpdateLeg) -> Arc<tokio::sync::Mutex<()>> {
    crate::backfill_util::file_lock(
        &csv_path(root, &leg.period, &leg.symbol.symbol).with_extension("collection-lock"),
    )
}
