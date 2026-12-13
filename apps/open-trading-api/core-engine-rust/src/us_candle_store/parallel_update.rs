//! CAL-0k: bounded futures, coordinate journals before batched snapshots.
//! Retry waits release workers; due retries lead within the D barrier.
//! No detached task can outlive the campaign gate. Recovery projects only the
//! contiguous settled prefix; completion beyond a hole remains authoritative.
use super::*;
use futures::{stream::FuturesUnordered, StreamExt};
use incremental::{Executor, Isolation, Policy};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Journal {
    pub campaign: String,
    pub revision: u64,
    /// Entry presence records a visit; only true records completed coverage.
    /// False entries may carry admission Busy and are independently retried.
    pub settled: BTreeMap<String, bool>,
}
struct Worker {
    id: String,
    /// Campaign members advance `done` and the contiguous journal. Carried
    /// coordinates only update their isolated record.
    counts: bool,
    shared: Arc<Mutex<UsUpdateState>>,
    previous: RefCell<(usize, i64, usize)>,
}
tokio::task_local! { static WORKER: Worker; }
pub(super) fn active() -> bool {
    WORKER.try_with(|_| ()).is_ok()
}
pub(super) fn stop_reason() -> Option<String> {
    WORKER
        .try_with(|w| w.shared.lock().unwrap().stopped_because.clone())
        .ok()
        .filter(|s| !s.is_empty())
}
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    revision: u64,
    #[serde(default)]
    updated_at: String,
    id: String,
    item: Isolation,
    errors: usize,
    calls: i64,
    done: usize,
    failed_legs: Vec<String>,
    daily_retries: Vec<UsDailyRetry>,
    no_trade: Vec<String>,
    stopped: String,
    /// Older records predate carried scheduling and always counted as campaign work.
    #[serde(default = "counts_by_default")]
    counts: bool,
}
fn counts_by_default() -> bool {
    true
}
pub(super) fn dir(root: &str, campaign: &str, periods: bool) -> PathBuf {
    store_dir(root)
        .join("us-update-coordinates")
        .join(if periods { "period" } else { "daily" })
        .join(crate::calendar_contract::hash(campaign.as_bytes()))
}
impl Record {
    fn apply(self, st: &mut UsUpdateState) {
        st.journal.revision = self.revision;
        if !self.updated_at.is_empty() {
            st.updated_at = self.updated_at;
        }
        if self.counts
            && (self.item.state.execution_state == crate::candle_store::UpdateExecutionState::Settled
                || (self.item.state.last_error_class == "generation_busy"
                    && self.item.state.coverage_state
                        == crate::candle_store::UpdateCoverageState::MissingRetryable
                    && self.item.state.next_retry_at.is_some()))
        {
            st.journal.settled.insert(
                self.id.clone(),
                self.item.state.coverage_state.is_complete(),
            );
        }
        st.failed_legs.retain(|id| id != &self.id);
        // Successful ordinary coordinates live only in the compact settled map.
        // Keep previously isolated coordinates for their recovery diagnostics.
        if !should_retain_isolated(
            self.item.state.coverage_state.is_complete(),
            self.item.state.was_isolated,
        ) {
            st.isolated.remove(&self.id);
        } else {
            st.isolated.insert(self.id, self.item);
        }
        st.errors = self.errors;
        st.calls_used = self.calls;
        st.done = self.done;
        st.failed_legs.extend(self.failed_legs);
        st.failed_legs.sort();
        for retry in self.daily_retries {
            st.daily_retries
                .retain(|old| old.symbol != retry.symbol || old.trading_date != retry.trading_date);
            st.daily_retries.push(retry);
        }
        st.daily_retries
            .sort_by(|a, b| (&a.symbol, &a.trading_date).cmp(&(&b.symbol, &b.trading_date)));
        st.daily_no_trade_skips.extend(self.no_trade);
        st.daily_no_trade_skips.sort();
        st.daily_no_trade_skips.dedup();
        if !self.stopped.is_empty() {
            st.stopped_because = self.stopped;
        }
        sync_isolated_summary(st);
    }
}
/// A coordinate leaves the isolated map only when complete AND never isolated;
/// previously isolated coordinates stay for recovery diagnostics (B#31).
fn should_retain_isolated(is_complete: bool, was_isolated: bool) -> bool {
    !is_complete || was_isolated
}
/// `unresolved_count` and `failed_cold` are derived from `isolated`; every
/// writer that changes `isolated` must refresh them before persisting.
pub(super) fn sync_isolated_summary(st: &mut UsUpdateState) {
    st.unresolved_count = st
        .isolated
        .values()
        .filter(|i| !i.state.coverage_state.is_complete())
        .count();
    st.failed_cold = st
        .isolated
        .values()
        .filter(|i| i.leg.tier.is_cold() && !i.state.coverage_state.is_complete())
        .map(|i| i.leg.symbol.symbol.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
}
/// Drops minute legs left in `isolated` by an older campaign that were never
/// visited (no attempt, error, retry, resume or policy state). They are
/// re-planned from the minute cursor, so keeping them only bloats the
/// checkpoint. Anything with real execution history is preserved.
pub(super) fn prune_unvisited_superseded_minute_carry(st: &mut UsUpdateState) -> bool {
    if st.target_date.is_empty() {
        return false;
    }
    let before = st.isolated.len();
    let target = st.target_date.clone();
    st.isolated.retain(|_, item| {
        let unvisited = crate::candle_store::minute_ncnt(&item.leg.period).is_some()
            && item.leg.bucket_id != target
            && !item.state.was_isolated
            && item.state.execution_state == crate::candle_store::UpdateExecutionState::Queued
            && item.state.ls_attempts == 0
            && item.state.kis_attempts == 0
            && item.state.commit_intent.is_none()
            && item.state.manual_retry_id.is_none()
            && item.state.last_error_class.is_empty()
            && item.minute_resume.is_none()
            && item.policy_retired_execution.is_none();
        !unvisited
    });
    st.isolated.len() != before
}
pub(super) fn project(st: &mut UsUpdateState, legs: &[UpdateLeg]) {
    while let Some(leg) = legs.get(st.next_leg) {
        if !st
            .journal
            .settled
            .contains_key(&incremental::key(&incremental::normalized_legacy_leg(
                st, leg,
            )))
        {
            break;
        }
        st.next_leg += 1;
    }
    st.legs_attempted = st.next_leg;
    st.cursor = next_update_cursor(legs, st.next_leg, &st.cursor);
}
// Cache parsed records, never the load outcome or directory listing. Every
// lookup stats the file: atomic replacement, in-place corruption, permissions,
// missing entries and failed directory reads must remain observable. Bound the
// cache to four campaigns (daily/period plus their replacements).
#[derive(PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
    readonly: bool,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64, u32),
}
fn stamp(path: &Path) -> Result<Stamp> {
    let m = std::fs::metadata(path)?;
    Ok(Stamp {
        len: m.len(),
        modified: m.modified()?,
        readonly: m.permissions().readonly(),
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino(), m.ctime(), m.ctime_nsec(), m.mode())
        },
    })
}
#[derive(Default)]
struct ReadCache {
    directory: PathBuf,
    records: HashMap<PathBuf, (Stamp, Arc<Record>)>,
}
static READ_CACHE: LazyLock<Mutex<Vec<ReadCache>>> = LazyLock::new(Default::default);
#[derive(Default, Debug)]
pub(super) struct LoadIo {
    pub file_reads: usize,
    pub record_reads: usize,
    pub record_stats: usize,
}
pub(super) fn load(root: &str, periods: bool) -> Result<UsUpdateState> {
    load_measured(root, periods, &mut LoadIo::default())
}
pub(super) fn load_measured(root: &str, periods: bool, io: &mut LoadIo) -> Result<UsUpdateState> {
    let mut st = load_unpruned(root, periods, io)?;
    // A legacy bloated checkpoint must not enter memory with its old carry.
    if prune_unvisited_superseded_minute_carry(&mut st) {
        sync_isolated_summary(&mut st);
    }
    Ok(st)
}
fn load_unpruned(root: &str, periods: bool, io: &mut LoadIo) -> Result<UsUpdateState> {
    let path = native_update_path(root, periods);
    io.file_reads += 1;
    let mut st: UsUpdateState = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(UsUpdateState::default()),
        Err(e) => return Err(e.into()),
    };
    // Thaw even when the journal directory is absent; loss of a manifest must
    // never turn a running frozen campaign into a writable empty replacement.
    let frozen: Option<(UpdatePlan, Vec<UpdateLeg>)> = if st.frozen_work_ref.is_empty() {
        None
    } else {
        io.file_reads += 1;
        Some(
            crate::candle_due::thaw_work(root, &st.frozen_work_ref)
                .map_err(|error| error.context("campaign_manifest_unavailable"))?,
        )
    };
    if st.journal.campaign != st.campaign_id || st.journal.campaign.is_empty() {
        return Ok(st);
    }
    let directory = dir(root, &st.campaign_id, periods);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(st),
        Err(e) => return Err(e.into()),
    };
    let mut caches = READ_CACHE.lock().unwrap();
    let index = if let Some(index) = caches.iter().position(|c| c.directory == directory) {
        index
    } else {
        if caches.len() == 4 {
            caches.remove(0);
        }
        caches.push(ReadCache {
            directory,
            ..Default::default()
        });
        caches.len() - 1
    };
    let cache = &mut caches[index].records;
    let mut seen = HashSet::new();
    let mut records = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|v| v == "json") {
            io.record_stats += 1;
            let before = stamp(&path)?;
            let record = match cache.get(&path).filter(|(old, _)| old == &before) {
                Some((_, record)) => record.clone(),
                None => {
                    io.file_reads += 1;
                    io.record_reads += 1;
                    let record: Record = serde_json::from_slice(&std::fs::read(&path)?)?;
                    anyhow::ensure!(
                        record.id == incremental::key(&record.item.leg)
                            && incremental::same_coordinate(&record.item, &record.item.leg)
                            && (!record.item.state.coverage_state.is_complete()
                                || incremental::has_completion_proof(&record.item)),
                        "invalid coordinate journal identity/proof"
                    );
                    let record = Arc::new(record);
                    // A racing writer is safe to replay, but not to cache under
                    // metadata describing different bytes.
                    if before == stamp(&path)? {
                        cache.insert(path.clone(), (before, record.clone()));
                    }
                    record
                }
            };
            seen.insert(path);
            if record.revision > st.journal.revision {
                records.push(record);
            }
        }
    }
    cache.retain(|path, _| seen.contains(path));
    drop(caches);
    records.sort_by_key(|r| r.revision);
    for record in records {
        (*record).clone().apply(&mut st);
    }
    if let Some((_, legs)) = frozen {
        project(&mut st, &legs);
    }
    Ok(st)
}
pub(super) fn save(root: &str, local: &UsUpdateState, budget: &RunBudget) -> Option<Result<()>> {
    crate::candle_trash::checkpoint_scope(|| {
    WORKER
        .try_with(|worker| {
            let mut st = worker.shared.lock().unwrap();
            let item = local
                .inflight
                .as_ref()
                .or_else(|| local.isolated.get(&worker.id))
                .ok_or_else(|| anyhow!("worker coordinate missing: {}", worker.id))?
                .clone();
            let mut previous = worker.previous.borrow_mut();
            let complete = item.state.execution_state
                == crate::candle_store::UpdateExecutionState::Settled
                && item.state.coverage_state.is_complete();
            let newly_done = worker.counts
                && complete
                && !st.journal.settled.get(&worker.id).copied().unwrap_or(false);
            let record = Record {
                revision: st.journal.revision + 1,
                updated_at: Utc::now().to_rfc3339(),
                id: worker.id.clone(),
                item,
                errors: st.errors + local.errors.saturating_sub(previous.0),
                calls: st.calls_used + budget.used.saturating_sub(previous.1),
                done: st.done + usize::from(newly_done),
                failed_legs: vec![
                    worker.id.clone();
                    st.failed_legs.iter().filter(|id| *id == &worker.id).count()
                        + local.failed_legs.len().saturating_sub(previous.2)
                ],
                daily_retries: local.daily_retries.clone(),
                no_trade: local.daily_no_trade_skips.clone(),
                stopped: local.stopped_because.clone(),
                counts: worker.counts,
            };
            let body = serde_json::to_string(&record)?;
            crate::backfill_util::write_atomic(
                &dir(root, &st.campaign_id, st.period_only).join(format!(
                    "{}.json",
                    crate::calendar_contract::hash(worker.id.as_bytes())
                )),
                &body,
            )?;
            update_metrics::checkpoint_write(body.len());
            record.apply(&mut st);
            *previous = (local.errors, budget.used, local.failed_legs.len());
            if st.journal.revision % 128 == 0 {
                snapshot(root, &st)?;
            }
            Ok(())
        })
        .ok()
    })
}
pub(super) fn snapshot(root: &str, st: &UsUpdateState) -> Result<()> {
    crate::candle_trash::checkpoint_scope(|| {
    let mut clean = st.clone();
    scrub_retired_update(root, &mut clean)?;
    prune_unvisited_superseded_minute_carry(&mut clean);
    sync_isolated_summary(&mut clean);
    // Intermediate snapshots must project the contiguous settled prefix too,
    // otherwise a long campaign reads next_leg/legs_attempted == 0.
    if !clean.frozen_legs.is_empty() {
        let legs = std::mem::take(&mut clean.frozen_legs);
        project(&mut clean, &legs);
        clean.frozen_legs = legs;
    }
    let st = &clean;
    let body = serde_json::to_string(st)?;
    crate::backfill_util::write_atomic(&native_update_path(root, st.period_only), &body)?;
    update_metrics::checkpoint_write(body.len());
    Ok(())
    })
}

pub(super) async fn run<E: Executor>(
    root: &str,
    st: &mut UsUpdateState,
    legs: &[UpdateLeg],
    carry: &[(String, UpdateLeg)],
    executor: &E,
    budget: &mut RunBudget,
    policy: &Policy,
) -> Result<()> {
    if st.journal.campaign != st.campaign_id {
        st.journal = Journal {
            campaign: st.campaign_id.clone(),
            ..Default::default()
        };
        prune_resolved_prior_campaign_isolated(st);
    }
    if let Some(item) = st.inflight.take() {
        st.isolated.insert(incremental::key(&item.leg), item);
    }
    // Like MK-2, a committed intent is reconciled before health admission.
    // No transport is required to settle it, including when every key is down.
    for leg in legs {
        let leg = incremental::normalized_legacy_leg(st, leg);
        let id = incremental::key(&leg);
        if st.journal.settled.get(&id).copied().unwrap_or(false) {
            continue;
        }
        let intent = st
            .isolated
            .get(&id)
            .filter(|item| {
                matches!(
                    item.state.execution_state,
                    crate::candle_store::UpdateExecutionState::LsInflight
                        | crate::candle_store::UpdateExecutionState::KisInflight
                )
            })
            .and_then(|item| item.state.commit_intent.clone());
        if let Some(intent) = intent {
            let lock = collection_gate::coordinate(root, &leg);
            let _guard = lock.lock().await;
            // `None` (unresolved `by-id` life): nothing committed; never read the legacy path.
            let committed = match leg_collection_csv_path(root, &leg) {
                Some(path) => crate::candle_wal::collection_committed(root, &path, &intent)?,
                None => false,
            };
            if committed {
                let mut recovery = executor
                    .fork()
                    .ok_or_else(|| anyhow!("recovery executor unavailable"))?;
                if let incremental::Disposition::Settled(complete) =
                    incremental::one(root, st, &leg, &mut recovery, budget, policy).await?
                {
                    st.journal.settled.insert(id, complete);
                    st.done += usize::from(complete);
                }
            }
        }
    }
    project(st, legs);
    snapshot(root, st)?;
    // The durable replacement contains every unfinished coordinate before old
    // journals are reclaimed. Status readers never remove files.
    if let Some(parent) = dir(root, &st.campaign_id, st.period_only).parent() {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if entry.path() != dir(root, &st.campaign_id, st.period_only)
                    && name.len() == 64
                    && name.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                        tracing::warn!(%error, "US obsolete coordinate journal cleanup deferred");
                    }
                }
            }
        }
    }
    let shared = Arc::new(Mutex::new(st.clone()));
    let mut template = st.clone();
    template.isolated.clear();
    template.inflight = None;
    template.journal.settled.clear();
    template.frozen_legs.clear();
    template.frozen_plan = None;
    template.daily_retries.clear();
    template.failed_legs.clear();
    template.daily_no_trade_skips.clear();
    template.errors = 0;
    let mut workers = FuturesUnordered::new();
    let mut next = st.next_leg;
    let mut retry_wait = VecDeque::<usize>::new();
    // Carried minutes share the same worker pool and admission as current work.
    // Rotate the backlog after the persisted cursor, then interleave one carry
    // coordinate with one current minute coordinate so neither lane starves.
    let minute_stage = legs.iter()
        .position(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
        .unwrap_or(legs.len());
    let mut carry_pending = {
        let mut items = carry.to_vec();
        items.sort_by_key(|(_, leg)| super::minute_order_key(leg));
        let after = items.partition_point(|(_, leg)| {
            super::minute_order_key(leg) <= st.minute_rotation_cursor
        });
        items.rotate_left(after);
        VecDeque::from(items)
    };
    let mut prefer_carry = st.carry_minute_first;
    let mut ticket = None;
    let mut daily_inflight = 0usize;
    let mut failure = None;
    let limited = budget.limited;
    let mut available = budget.remaining.max(0);
    let changed = collection_gate::changed(root);
    loop {
        let mut carry_locked = 0usize;
        // Registered before any admission attempt so a slot release is never missed.
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if crate::candle_store::collection_gate::paused(root) {
            shared.lock().unwrap().stopped_because = "collectors_paused".into();
        }
        let stopped = shutdown_gate::is_shutting_down(root) || !shared.lock().unwrap().stopped_because.is_empty()
            || !policy.permits(std::time::Duration::ZERO);
        while !stopped
            && workers.len() < collection_gate::cap()
            && (next < legs.len() || !retry_wait.is_empty() || !carry_pending.is_empty())
        {
            if limited && available == 0 {
                if workers.is_empty() {
                    shared.lock().unwrap().stopped_because = "runaway_guard".into();
                }
                break;
            }
            // D/W/M/Y barrier: fresh minute work waits for daily workers and for
            // daily retries still in backoff. Due retries themselves may lead.
            let at_daily_barrier = next >= minute_stage
                && (daily_inflight > 0
                    || retry_wait.iter().any(|index| *index < minute_stage));
            // Due current retries lead; fresh coordinates use slots during backoff.
            let retry_position = {
                let state = shared.lock().unwrap();
                retry_wait.iter().position(|index| {
                    let leg = incremental::normalized_legacy_leg(st, &legs[*index]);
                    state
                        .isolated
                        .get(&incremental::key(&leg))
                        .and_then(|item| item.state.next_retry_at.as_deref())
                        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                        .is_none_or(|at| at <= incremental::retry_now())
                })
            };
            let (leg, id, fresh_pick, retry_pick, is_carry) = if let Some(position) = retry_position {
                let leg = incremental::normalized_legacy_leg(st, &legs[retry_wait[position]]);
                let id = incremental::key(&leg);
                (leg, id, false, Some(position), false)
            } else if at_daily_barrier {
                break;
            } else if next < minute_stage {
                let leg = incremental::normalized_legacy_leg(st, &legs[next]);
                let id = incremental::key(&leg);
                (leg, id, true, None, false)
            } else {
                while next < legs.len() {
                    let leg = incremental::normalized_legacy_leg(st, &legs[next]);
                    if shared.lock().unwrap().journal.settled
                        .contains_key(&incremental::key(&leg))
                    {
                        next += 1;
                    } else {
                        break;
                    }
                }
                while let Some((id, _)) = carry_pending.front() {
                    let complete = shared.lock().unwrap().isolated.get(id)
                        .is_none_or(|item| item.state.coverage_state.is_complete());
                    if complete {
                        carry_pending.pop_front();
                    } else {
                        break;
                    }
                }
                let current_available = next < legs.len();
                let carry_available = !carry_pending.is_empty();
                if !current_available && !carry_available {
                    break;
                }
                if carry_available && (prefer_carry || !current_available) {
                    let (id, leg) = carry_pending.pop_front().expect("carry candidate");
                    (leg, id, false, None, true)
                } else {
                    let leg = incremental::normalized_legacy_leg(st, &legs[next]);
                    let id = incremental::key(&leg);
                    (leg, id, true, None, false)
                }
            };
            if shared.lock().unwrap().journal.settled.contains_key(&id) {
                if let Some(position) = retry_pick {
                    retry_wait.remove(position);
                } else if fresh_pick {
                    next += 1;
                }
                continue;
            }
            let coordinate = collection_gate::coordinate(root, &leg);
            let Ok(guard) = coordinate.try_lock_owned() else {
                // A held coordinate must not drop or starve a carried leg: requeue it
                // at the back and let other legs use the free slots. A tick that has
                // already rotated the whole backlog without progress stops.
                if is_carry {
                    carry_pending.push_back((id, leg));
                    carry_locked += 1;
                    if next < legs.len() || carry_locked < carry_pending.len() {
                        prefer_carry = false;
                        continue;
                    }
                }
                break;
            };
            let waiter =
                ticket.get_or_insert_with(|| collection_gate::Ticket::new(root, &leg.period));
            let healthy = tokio::select! {
                _ = shutdown_gate::wait_for_shutdown(root) => {
                    if is_carry { carry_pending.push_front((id, leg)); }
                    break
                }
                healthy = executor.healthy_keys(&leg.period) => healthy,
            };
            if shutdown_gate::is_shutting_down(root) || !policy.permits(std::time::Duration::ZERO) {
                if is_carry { carry_pending.push_front((id, leg)); }
                break;
            }
            let Some(slot) = waiter.enter(healthy) else {
                if is_carry { carry_pending.push_front((id, leg)); }
                break;
            };
            ticket = None;
            let mut local = template.clone();
            if let Some(item) = shared.lock().unwrap().isolated.get(&id) {
                local.isolated.insert(id.clone(), item.clone());
            }
            let mut worker_executor = executor
                .fork()
                .ok_or_else(|| anyhow!("parallel executor unavailable"))?;
            let is_minute = crate::candle_store::minute_ncnt(&leg.period).is_some();
            let order_key = is_minute.then(|| super::minute_order_key(&leg));
            let schedule_index = if is_carry {
                usize::MAX
            } else if let Some(position) = retry_pick {
                retry_wait[position]
            } else {
                next
            };
            let worker = Worker {
                id,
                counts: !is_carry,
                shared: shared.clone(),
                previous: RefCell::new((0, 0, 0)),
            };
            let allowance = if limited {
                // One healthy key retains the original entire run allowance.
                // Multiple slots reserve disjoint shares before any transport.
                let free = healthy
                    .min(collection_gate::cap())
                    .saturating_sub(workers.len())
                    .max(1);
                (available / free as i64).max(1) as u32
            } else {
                0
            };
            available -= i64::from(allowance);
            workers.push(async move {
                let (_guard, _slot) = (guard, slot);
                let mut local_budget = RunBudget::new(allowance);
                let result = collection_gate::scope(WORKER.scope(worker, async {
                    let result = incremental::one(
                        root,
                        &mut local,
                        &leg,
                        &mut worker_executor,
                        &mut local_budget,
                        policy,
                    )
                    .await;
                    if result.is_ok() && local_budget.used == 0 {
                        incremental::persist(root, &mut local, &local_budget)?;
                    }
                    result
                }))
                .await;
                (
                    schedule_index,
                    result,
                    if limited {
                        local_budget.remaining.max(0)
                    } else {
                        0
                    },
                )
            });
            update_metrics::inflight(workers.len());
            carry_locked = 0;
            if !is_carry && schedule_index < minute_stage {
                daily_inflight += 1;
            }
            if let Some(order_key) = order_key {
                prefer_carry = !is_carry;
                let mut state = shared.lock().unwrap();
                state.minute_rotation_cursor = order_key;
                state.carry_minute_first = prefer_carry;
            }
            if let Some(position) = retry_pick {
                retry_wait.remove(position);
            } else if fresh_pick {
                next += 1;
            }
        }
        if workers.is_empty()
            && (stopped || (next == legs.len() && retry_wait.is_empty() && carry_pending.is_empty()))
        {
            break;
        }
        let wait = {
            let state = shared.lock().unwrap();
            retry_wait_duration(
                retry_wait.iter().filter_map(|index| {
                    let leg = incremental::normalized_legacy_leg(st, &legs[*index]);
                    state
                        .isolated
                        .get(&incremental::key(&leg))
                        .and_then(|item| item.state.next_retry_at.as_deref())
                        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                }),
                incremental::retry_now(),
            )
        };
        tokio::select! {
            result = workers.next(), if !workers.is_empty() => {
                if let Some((index, result, unused)) = result {
                    available += unused;
                    if index < minute_stage {
                        daily_inflight = daily_inflight.saturating_sub(1);
                    }
                    if index < legs.len()
                        && matches!(result, Ok(incremental::Disposition::RetryWait))
                    {
                        retry_wait.push_back(index);
                    }
                    if let Err(e) = result {
                        shared.lock().unwrap().stopped_because = "worker_failed".into();
                        failure = Some(e);
                    }
                }
            },
            _ = shutdown_gate::wait_for_shutdown(root), if !stopped => {},
            _ = &mut notified, if !stopped => {},
            _ = tokio::time::sleep(wait) => {},
        }
    }
    *st = shared.lock().unwrap().clone();
    project(st, legs);
    if !policy.permits(std::time::Duration::ZERO) && st.stopped_because.is_empty() {
        st.stopped_because = "window_exceeded".into();
    }
    budget.used = st.calls_used;
    if limited {
        budget.remaining = available;
    }
    snapshot(root, st)?;
    match failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// How long the scheduler may sleep before the nearest *future* retry time. Entries
/// already due are woken by a finishing worker or a released slot (`notified`), so a
/// timer for them would only spin; with nothing in the future the 1s guard applies.
pub(super) fn retry_wait_duration(
    times: impl IntoIterator<Item = chrono::DateTime<chrono::FixedOffset>>,
    now: chrono::DateTime<chrono::Utc>,
) -> std::time::Duration {
    const GUARD: std::time::Duration = std::time::Duration::from_secs(1);
    times
        .into_iter()
        .filter(|at| at.with_timezone(&chrono::Utc) > now)
        .filter_map(|at| at.signed_duration_since(now).to_std().ok())
        .min()
        .unwrap_or(GUARD)
        .clamp(std::time::Duration::from_millis(10), GUARD)
}

/// Campaign rollover keeps every unfinished item and the current campaign's
/// resolved `was_isolated` diagnostics; a resolved item from an earlier campaign
/// is dropped so `_us_update.json` stays bounded across rollovers.
pub(super) fn prune_resolved_prior_campaign_isolated(st: &mut UsUpdateState) {
    let campaign = st.campaign_id.clone();
    st.isolated.retain(|_, item| {
        !item.state.coverage_state.is_complete()
            || (item.state.was_isolated && item.state.campaign_id == campaign)
    });
    sync_isolated_summary(st);
}

pub(super) fn retire_journals(root: &str, st: &UsUpdateState, symbol: &str) -> Result<()> {
    retire_coordinate_journals(root, st, symbol, None)
}
pub(super) fn retire_coordinate_journals(root: &str, st: &UsUpdateState, symbol: &str, period: Option<&str>) -> Result<()> {
    let directory = dir(root,&st.campaign_id,st.period_only);
    let entries = match std::fs::read_dir(&directory) { Ok(e)=>e,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(()),Err(e)=>return Err(e.into()) };
    for entry in entries {
        let p=entry?.path(); if p.extension().is_none_or(|e| e!="json") {continue;}
        let record:Record=serde_json::from_slice(&std::fs::read(&p)?)?;
        if record.item.leg.symbol.symbol==symbol && period.is_none_or(|p|record.item.leg.period==p) { std::fs::remove_file(&p)?; crate::backfill_util::sync_parent(&p)?; }
    }
    Ok(())
}

#[cfg(test)]
mod retain_isolated_tests {
    use super::should_retain_isolated;
    #[test]
    fn only_complete_never_isolated_is_dropped() {
        assert!(!should_retain_isolated(true, false));
        assert!(should_retain_isolated(true, true));
        assert!(should_retain_isolated(false, false));
        assert!(should_retain_isolated(false, true));
    }
}
