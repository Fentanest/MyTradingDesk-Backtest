//! CAL-0k: one FIFO capacity pool for daily/period campaigns, daily retry and UC-3.
//! The coordinator remains the only authority for physical TR/key pacing.
use super::*;
use crate::candle_store::collection_gate::{
    canonical_root_path, gate_changed, max_inflight_cap, release_pool_slot, SlotPoolState,
};
pub(crate) use crate::candle_store::collection_gate::with_deadline;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

// 기존 호출자(`parallel_update`, 시험)는 `collection_gate::cap()` 이름을 쓴다.
pub(super) use crate::candle_store::collection_gate::max_inflight_cap as cap;

#[derive(Debug, thiserror::Error)]
#[error("collectors_paused")]
pub(super) struct CollectorsPaused;

static ACTIVE: LazyLock<Mutex<HashMap<PathBuf, SlotPoolState>>> =
    LazyLock::new(Default::default);

/// Wakes waiters the moment a slot is released or a queued ticket is cancelled.
pub(super) fn changed(root: &str) -> Arc<tokio::sync::Notify> {
    gate_changed(&ACTIVE, canonical_root_path(root), |state| &mut state.changed)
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
        let root = canonical_root_path(root);
        let mut all = ACTIVE.lock().unwrap();
        let id = all.entry(root.clone()).or_default().pool.enqueue();
        Self {
            root,
            id,
            tr: collection_tr(period),
        }
    }
    pub(super) fn enter(&self, healthy: usize) -> Option<Slot> {
        let mut all = ACTIVE.lock().unwrap();
        let pool = &mut all.get_mut(&self.root).unwrap().pool;
        let cap = max_inflight_cap();
        if pool.try_admit(self.id, self.tr, cap, Some(healthy.min(cap))) {
            Some(Slot {
                root: self.root.clone(),
                tr: self.tr,
            })
        } else {
            None
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let state = all.get_mut(&self.root).unwrap();
        state.pool.cancel(self.id);
        state.changed.notify_waiters();
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap();
        let state = all.get_mut(&self.root).unwrap();
        release_pool_slot(&mut state.pool, &state.changed, self.tr);
    }
}
tokio::task_local! { static ADMITTED: (); }
pub(super) async fn scope<T>(future: impl std::future::Future<Output = T>) -> T {
    ADMITTED.scope((), future).await
}
pub(super) async fn enter(state: &EngineState, period: &str) -> Result<Option<Slot>> {
    if ADMITTED.try_with(|_| ()).is_ok() {
        return Ok(None);
    }
    let ticket = Ticket::new(&state.data_root, period);
    let changed = changed(&state.data_root);
    let deadline = crate::candle_store::collection_gate::current_deadline()
        .unwrap_or_else(|| std::time::Instant::now() + backfill_leg_budget(period).0);
    loop {
        // Register before the admission attempt so a release in between is not lost.
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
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
        tokio::select! {
            _ = &mut notified => {}
            _ = shutdown_gate::wait_for_shutdown(&state.data_root) => {
                return Err(shutdown_gate::ShuttingDown.into());
            }
            _ = tokio::time::sleep(
                deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .min(std::time::Duration::from_secs(1)),
            ) => {}
        }
    }
}
pub(super) fn coordinate(root: &str, leg: &UpdateLeg) -> Arc<tokio::sync::Mutex<()>> {
    let path = leg_collection_csv_path(root, leg)
        .unwrap_or_else(|| unresolved_lock_path(root, &leg.period, &leg.symbol.symbol));
    crate::backfill_util::file_lock(&path.with_extension("collection-lock"))
}
