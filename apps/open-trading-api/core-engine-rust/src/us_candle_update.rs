//! M2: admitted run/leg lifetime covers raw evidence and checkpoint writes.
//! A busy coordinate admission is isolated before provider retry state or sends.
//! UB-F1: resume reconciles proven completed carry with its current false journal
//! before retry selection; journal and done are checkpointed together, without sends.
//! US-UPDATE-SPEED: durable retry waits yield parallel admission; bounded
//! historical isolation runs after the current campaign. Explicit integrity
//! rejection skips backoff; ambiguous and transient responses retain retries.
//! N7-B serial incremental executor. A failed prefix is not a rotation cursor:
//! persist the isolated coordinate first, then settle execution and keep coverage
//! incomplete. Retry work is bounded independently, never discarded at a cap.
//! U5: ingestion uses LS only. Existing KIS row provenance remains readable.
//! Provider rows must prove the exact due target and pass provenance/WAL guards.
//! C0 keeps regular D zero evidence local to D. Legacy skipped minute members
//! are revisited within their immutable campaign and existing call budget;
//! rewinding the whole cursor or replacing its denominator was rejected.
//! A stored map key alone is not completion evidence: leg/state coordinates and
//! nonempty proof IDs must agree before reuse. Same-coordinate proofs from an
//! earlier campaign remain valid; inventing a campaign freshness cutoff was rejected.
//! Historical KIS retry checkpoints settle without a supplement send.
//! An explicit or seven-day retry reopens the same isolated carry coordinate
//! before provider execution; failure counters remain as durable evidence. A
//! manually re-registered Y coordinate receives one persisted LS send only.
use super::*;
use crate::candle_store::{
    classify_attempt_error, UpdateCoordinateState, UpdateCoverageState as Coverage,
    UpdateErrorKind as ErrorKind, UpdateExecutionState as Execution, UpdateProvider as Provider,
};
use anyhow::anyhow;
use serde_json::Value;
use std::{
    future::Future,
    pin::Pin,
    time::{Duration as StdDuration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct MinuteResume {
    pub cursor: (String, String),
    pub observed_target: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("minute_walk_deferred")]
pub(super) struct MinuteWalkDeferred {
    pub resume: MinuteResume,
    pub policy_retired: bool,
}

tokio::task_local! {
    pub(super) static MINUTE_WALK: (Option<MinuteResume>, Option<Instant>);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Isolation {
    pub leg: UpdateLeg,
    pub state: UpdateCoordinateState,
    #[serde(default)]
    pub due: Option<crate::candle_due::Decision>,
    #[serde(default)]
    pub denominator: Option<crate::candle_due::Denominator>,
    /// Window evidence is separate from the coordinate completion proof.
    /// Older campaign records deserialize with an empty list and are replanned.
    #[serde(default)]
    pub supply_windows: Vec<SupplyRetryWindow>,
    /// Consecutive coordinate-local generation contention across invocations.
    #[serde(default)]
    pub busy_retry_count: u32,
    /// Admission waits overlay diagnostics/timing, never the provider cycle.
    #[serde(default)]
    pub busy_provider_error: Option<String>,
    #[serde(default)]
    pub busy_provider_retry_at: Option<String>,
    /// Execution state to restore once the operator re-enables this minute leg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_retired_execution: Option<Execution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minute_resume: Option<MinuteResume>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SupplyRetryWindow {
    pub id: String,
    pub state: String,
    pub expected_slots: usize,
    pub missing_slots: usize,
    pub policy_revision: String,
    pub observation_generation: String,
}

struct SupplyRetryPlan {
    windows: Vec<SupplyRetryWindow>,
    missing_outside_policy: usize,
    missing_in_policy: usize,
    changed_evidence: bool,
}

/// g3203 has a date bound and provider-issued continuation only. Keep its
/// existing date-level leg; this plan decides whether a settled retry is
/// needed, without manufacturing a minute cursor or changing request fields.
fn supply_retry_plan(
    root: &str,
    leg: &UpdateLeg,
    previous: &[SupplyRetryWindow],
) -> Result<Option<SupplyRetryPlan>> {
    if leg.period != "1m" {
        return Ok(None);
    }
    let policies = crate::provider_minute_cache::supply_windows(
        "LS",
        "g3203",
        &leg.symbol.symbol,
        "1m",
        &leg.target_date,
    );
    if policies.is_empty() {
        return Ok(None);
    }
    let date = chrono::NaiveDate::parse_from_str(&leg.target_date, "%Y-%m-%d")?;
    // The US trading date includes the prior ET 20:00 daytime segment and
    // ends before this date's ET 20:00 segment (the next trading date).
    let previous_date = date
        .pred_opt()
        .ok_or_else(|| anyhow!("retry_date_underflow"))?;
    let start =
        crate::us_session::local_naive_to_epoch(previous_date.and_hms_opt(20, 0, 0).unwrap());
    let end = crate::us_session::local_naive_to_epoch(date.and_hms_opt(20, 0, 0).unwrap());
    anyhow::ensure!(
        end > start && (end - start) % 60 == 0,
        "retry_day_grid_invalid"
    );
    let rows = crate::us_candle_store::read_range(
        root,
        "1m",
        &leg.symbol.symbol,
        Some(start),
        Some(end - 1),
    );
    let observed: HashSet<i64> = rows.iter().map(|row| row.ts).collect();
    let generation = crate::calendar_contract::hash(&serde_json::to_vec(&rows)?);
    let revision = crate::provider_minute_cache::supply_revision();
    let mut windows = Vec::new();
    let mut excluded = HashSet::new();
    for policy in policies {
        anyhow::ensure!(
            start <= policy.start_ts
                && policy.end_ts_exclusive <= end
                && policy.start_ts < policy.end_ts_exclusive
                && (policy.end_ts_exclusive - policy.start_ts) % 60 == 0,
            "retry_policy_window_invalid"
        );
        // One canonical row is new evidence for the window; the policy no
        // longer classifies its other absent slots as supply unavailable.
        if observed
            .iter()
            .any(|ts| policy.start_ts <= *ts && *ts < policy.end_ts_exclusive)
        {
            continue;
        }
        for ts in (policy.start_ts..policy.end_ts_exclusive).step_by(60) {
            excluded.insert(ts);
        }
        windows.push(SupplyRetryWindow {
            id: policy.id.clone(),
            state: "supply_unavailable".into(),
            expected_slots: ((policy.end_ts_exclusive - policy.start_ts) / 60) as usize,
            missing_slots: ((policy.end_ts_exclusive - policy.start_ts) / 60) as usize,
            policy_revision: revision.into(),
            observation_generation: generation.clone(),
        });
    }
    let mut outside = 0;
    let mut inside = 0;
    for ts in (start..end).step_by(60) {
        if observed.contains(&ts) {
            continue;
        }
        if excluded.contains(&ts) {
            inside += 1;
        } else {
            outside += 1;
        }
    }
    let changed_evidence = previous
        .iter()
        .any(|old| old.policy_revision != revision || old.observation_generation != generation);
    Ok(Some(SupplyRetryPlan {
        windows,
        missing_outside_policy: outside,
        missing_in_policy: inside,
        changed_evidence,
    }))
}

pub(super) struct Policy {
    pub deadline: Option<Instant>,
    pub delays: [StdDuration; 2],
}

// Only the provider retry cycle uses this test clock. Production continues to
// read UTC; scoped tests advance UTC with Tokio's paused monotonic clock.
#[cfg(test)]
tokio::task_local! {
    static RETRY_CLOCK: (chrono::DateTime<Utc>, tokio::time::Instant);
}

pub(super) fn retry_now() -> chrono::DateTime<Utc> {
    #[cfg(test)]
    if let Ok(now) = RETRY_CLOCK.try_with(|(utc, start)| {
        *utc + Duration::from_std(start.elapsed()).expect("test retry clock overflow")
    }) {
        return now;
    }
    Utc::now()
}
impl Policy {
    /// 일일 갱신(NB1): 기한 없이 끝날 때까지 돈다.
    pub fn unbounded() -> Self {
        Self {
            deadline: None,
            delays: [StdDuration::from_secs(60), StdDuration::from_secs(300)],
        }
    }
    pub fn production(seconds: u64) -> Self {
        Self {
            deadline: Some(Instant::now() + StdDuration::from_secs(seconds)),
            delays: [StdDuration::from_secs(60), StdDuration::from_secs(300)],
        }
    }
    pub(super) fn permits(&self, delay: StdDuration) -> bool {
        self.deadline.is_none_or(|end| Instant::now() + delay < end)
    }
}

pub(super) trait Executor: Sized {
    fn fork(&self) -> Option<Self> {
        None
    }
    fn healthy_keys(&self, _period: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
        Box::pin(async { 1 })
    }

    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        provider: Provider,
        budget: &'a mut RunBudget,
        max_physical_attempts: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>>;
    fn observation_target(&self) -> Option<&str> {
        None
    }
}

#[derive(Clone)]
pub(super) struct Production<'a> {
    pub state: &'a EngineState,
    pub regular_target: String,
    pub weekend_now: Option<i64>,
}
impl Executor for Production<'_> {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn healthy_keys(&self, period: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
        let tr = collection_tr(period);
        Box::pin(async move {
            match self.state.ls_auth.as_ref() {
                Some(ls) => ls.healthy_collection_keys(tr).await,
                None => 0,
            }
        })
    }

    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        provider: Provider,
        budget: &'a mut RunBudget,
        max_physical_attempts: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        Box::pin(async move {
            anyhow::ensure!(provider == Provider::Ls, "US incremental executor requires LS");
            update_symbol_period(
                self.state,
                UpdatePeriodRequest {
                    completion: leg.completion.as_ref(),
                    sym: &leg.symbol,
                    period: &leg.period,
                    target_trading_date: &leg.target_date,
                    bucket_id: &leg.bucket_id,
                    observe_trading_date: (leg.period == "D"
                        && self.regular_target != leg.target_date)
                        .then_some(self.regular_target.as_str()),
                    daily_back_days: leg.daily_back_days,
                    budget,
                    max_physical_attempts,
                    weekend_now: self.weekend_now,
                },
            )
            .await
        })
    }
    fn observation_target(&self) -> Option<&str> {
        Some(&self.regular_target)
    }
}

/// "regular" is the legacy checkpoint namespace, including for all-session
/// direct minute bars. Old and new manifests must resolve the same coordinate.
/// A resolved `security_key` keeps two lives of one ticker apart.
pub(super) fn key(leg: &UpdateLeg) -> String {
    match &leg.security_key {
        Some(key) => format!(
            "us:regular:{}:{key}:{}:{}",
            leg.symbol.symbol, leg.period, leg.bucket_id
        ),
        None => format!(
            "us:regular:{}:{}:{}",
            leg.symbol.symbol, leg.period, leg.bucket_id
        ),
    }
}
pub(super) fn same_coordinate(item: &Isolation, leg: &UpdateLeg) -> bool {
    item.leg.symbol.symbol == leg.symbol.symbol
        && item.leg.symbol.exchange == leg.symbol.exchange
        && item.leg.symbol.exchcd == leg.symbol.exchcd
        && item.leg.security_key == leg.security_key
        && item.leg.period == leg.period
        && item.leg.target_date == leg.target_date
        && item.leg.bucket_id == leg.bucket_id
        && item.state.asset == "equity"
        && item.state.market == "us"
        && item.state.venue == "regular"
        && item.state.symbol == leg.symbol.symbol
        && item.state.timeframe == leg.period
        && item.state.bucket_id == leg.bucket_id
}

pub(super) fn normalized_legacy_leg(st: &UsUpdateState, leg: &UpdateLeg) -> UpdateLeg {
    let mut leg = leg.clone();
    if leg.target_date.is_empty() {
        leg.target_date = st.target_date.clone();
    }
    if leg.bucket_id.is_empty() {
        leg.bucket_id = leg.target_date.clone();
    }
    leg
}
pub(super) fn has_completion_proof(item: &Isolation) -> bool {
    item.state.coverage_state.is_complete()
        && !item.state.proof_ids.is_empty()
        && item.state.proof_ids.iter().all(|id| !id.is_empty())
}
fn retry_weekend_queue(
    root: &str,
    leg: &UpdateLeg,
    next_retry_at: Option<&str>,
    reason: &str,
) -> Result<()> {
    let now = Utc::now().timestamp();
    let next = next_retry_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.timestamp())
        .unwrap_or(now + 1)
        .max(now + 1);
    crate::weekend_period_queue::retry_confirmed_period_if_present(
        root,
        crate::weekend_period_queue::ConfirmedPeriodTransition {
            market: "us",
            venue: &leg.symbol.exchange,
            symbol: &leg.symbol.symbol,
            period: &leg.period,
            bucket_id: &leg.bucket_id,
            occurred_at: next,
            reason,
        },
    )?;
    Ok(())
}

fn isolate_weekend_queue(root: &str, leg: &UpdateLeg, reason: &str) -> Result<()> {
    crate::weekend_period_queue::isolate_confirmed_period_if_present(
        root,
        crate::weekend_period_queue::ConfirmedPeriodTransition {
            market: "us",
            venue: &leg.symbol.exchange,
            symbol: &leg.symbol.symbol,
            period: &leg.period,
            bucket_id: &leg.bucket_id,
            occurred_at: Utc::now().timestamp(),
            reason,
        },
    )?;
    Ok(())
}

fn resume_weekend_queue(root: &str, leg: &UpdateLeg, reason: &str) -> Result<()> {
    crate::weekend_period_queue::resume_isolated_confirmed_period_if_present(
        root,
        crate::weekend_period_queue::PeriodQueueKey {
            market: "us".into(),
            venue: leg.symbol.exchange.clone(),
            symbol: leg.symbol.symbol.clone(),
            period: leg.period.clone(),
            bucket_id: leg.bucket_id.clone(),
        },
        Utc::now().timestamp(),
        reason,
    )?;
    Ok(())
}

fn complete_weekend_queue(root: &str, leg: &UpdateLeg) -> Result<()> {
    crate::weekend_period_queue::complete_confirmed_period_if_present(
        root,
        "us",
        &leg.symbol.exchange,
        &leg.symbol.symbol,
        &leg.period,
        &leg.bucket_id,
        Utc::now().timestamp(),
    )?;
    Ok(())
}

pub(super) fn fresh(st: &UsUpdateState, leg: &UpdateLeg) -> Isolation {
    let now = Utc::now().to_rfc3339();
    Isolation {
        leg: leg.clone(),
        due: st
            .boundary_plan
            .decisions
            .get(if crate::candle_store::minute_ncnt(&leg.period).is_some() {
                "D"
            } else {
                &leg.period
            })
            .cloned(),
        denominator: st.denominator.clone(),
        supply_windows: Vec::new(),
        busy_retry_count: 0,
        busy_provider_error: None,
        busy_provider_retry_at: None,
        policy_retired_execution: None,
        minute_resume: None,
        state: UpdateCoordinateState {
            campaign_id: st.campaign_id.clone(),
            asset: "equity".into(),
            market: "us".into(),
            venue: "regular".into(),
            symbol: leg.symbol.symbol.clone(),
            timeframe: leg.period.clone(),
            bucket_id: leg.bucket_id.clone(),
            first_seen_at: now.clone(),
            last_seen_at: now,
            ..Default::default()
        },
    }
}
// Frozen period plans from before the calendar gate removal can still
// carry explicit missing buckets. Retain their exhaustion diagnostic for
// the new LS terminal state alongside the legacy checkpoint cases.
fn record_ls_terminal_periods(root: &str, st: &mut UsUpdateState) {
    use crate::candle_store::period_completion::PeriodExhaustion;

    for item in st.isolated.values().filter(|item| {
        item.state.execution_state == Execution::Settled
            && item.state.coverage_state == Coverage::MissingTerminal
            && item.state.ls_attempts >= 2
    }) {
        let leg = &item.leg;
        let Some(plan) = leg.completion.as_ref().filter(|plan| !plan.missing.is_empty()) else {
            continue;
        };
        let key = format!("{}:{}", leg.symbol.symbol, leg.period);
        if st.period_exhausted.get(&key).is_some_and(|saved| {
            saved.campaign_id == item.state.campaign_id && item.state.manual_retry_id.is_none()
        }) {
            continue;
        }
        let stored = read_range(root, &leg.period, &leg.symbol.symbol, None, None);
        let stored_buckets = period_completion::membership(&stored, &leg.period);
        let missing: std::collections::BTreeSet<_> =
            plan.missing.difference(&stored_buckets).cloned().collect();
        if !missing.is_empty() {
            st.period_exhausted.insert(key, PeriodExhaustion {
                stored_hash: Some(crate::calendar_contract::hash(
                    &serde_json::to_vec(&stored).expect("candle encoding"),
                )),
                allowed: plan.allowed.clone(),
                missing,
                campaign_id: item.state.campaign_id.clone(),
                error_class: item.state.last_error_class.clone(),
            });
        }
    }
}

pub(super) fn persist(root: &str, st: &mut UsUpdateState, budget: &RunBudget) -> Result<()> {
    crate::candle_trash::checkpoint_scope(|| {
    let _timer = update_metrics::timer(update_metrics::Phase::Checkpoint);
    if let Some(result) = parallel_update::save(root, st, budget) {
        return result;
    }
    period_completion::record_exhausted(root, st);
    record_ls_terminal_periods(root, st);
    st.updated_at = Utc::now().to_rfc3339();
    st.budget_left = budget.remaining;
    st.calls_used = budget.used;
    scrub_retired_update(root, st)?;
    parallel_update::prune_unvisited_superseded_minute_carry(st);
    parallel_update::sync_isolated_summary(st);
    let body = serde_json::to_string(st)?;
    crate::backfill_util::write_atomic(&native_update_path(root, st.period_only), &body)?;
    update_metrics::checkpoint_write(body.len());
    #[cfg(test)]
    parallel_update::test_note_snapshot_write();
    Ok(())
    })
}
#[derive(Debug, PartialEq)]
pub(super) enum Disposition {
    Settled(bool),
    RetryWait,
    Deferred,
    Breaker,
}

pub(super) fn isolate_generation_busy(
    root: &str,
    st: &mut UsUpdateState,
    leg: &UpdateLeg,
    budget: &RunBudget,
    mut item: Isolation,
    error: anyhow::Error,
) -> Result<Disposition> {
    let id = key(leg);
    update_metrics::updater_error("generation_busy", None);
    st.errors += 1;
    item.state.was_isolated = true;
    // Keep queued/retry/inflight provider state and reservations. Inflight
    // intents are reconciled against the WAL after admission, before any send.
    if item.state.last_error_class != "generation_busy" {
        item.busy_provider_error = Some(item.state.last_error_class.clone());
        item.busy_provider_retry_at = item.state.next_retry_at.clone();
    }
    item.state.coverage_state = Coverage::MissingRetryable;
    item.state.last_error_class = "generation_busy".into();
    // Admission overlays the error class until the provider cycle resumes.
    // Keep the provider message paired with the class restored on resume.
    if item.busy_provider_error.as_deref().is_none_or(str::is_empty) {
        item.state.last_error = format!("{error:#}");
    }
    item.state.last_seen_at = Utc::now().to_rfc3339();
    item.busy_retry_count = item.busy_retry_count.saturating_add(1);
    let shift = item.busy_retry_count.saturating_sub(1).min(9);
    let seconds = (1_i64 << shift).min(300);
    item.state.next_retry_at = Some((Utc::now() + Duration::seconds(seconds)).to_rfc3339());
    st.failed_legs.push(id.clone());
    st.inflight = Some(item.clone());
    isolate_weekend_queue(root, leg, "generation_busy")?;
    st.isolated.insert(id, item);
    st.inflight = None;
    persist(root, st, budget)?;
    Ok(Disposition::Settled(false))
}

pub(super) async fn one<E: Executor>(
    root: &str,
    st: &mut UsUpdateState,
    leg: &UpdateLeg,
    executor: &mut E,
    budget: &mut RunBudget,
    policy: &Policy,
) -> Result<Disposition> {
    one_with_cycle_reset(root, st, leg, executor, budget, policy, true).await
}

fn mark_missing_terminal(item: &mut Isolation) {
    item.state.execution_state = Execution::Settled;
    item.state.coverage_state = Coverage::MissingTerminal;
    item.state.was_isolated = true;
    item.state.next_retry_at = Some((Utc::now() + Duration::days(7)).to_rfc3339());
}

fn minute_refused(root: &str, leg: &UpdateLeg) -> bool {
    crate::candle_store::minute_ncnt(&leg.period).is_some()
        && !minute_leg_admitted(root, &leg.symbol.symbol, &leg.period)
}

fn retire_minute(item: &mut Isolation) {
    item.policy_retired_execution.get_or_insert(item.state.execution_state);
    item.state.execution_state = Execution::Settled;
}

fn persist_retired_minute(
    root: &str, st: &mut UsUpdateState, mut item: Isolation, budget: &RunBudget,
) -> Result<Disposition> {
    retire_minute(&mut item);
    st.inflight = None;
    st.isolated.insert(key(&item.leg), item);
    persist(root, st, budget)?;
    Ok(Disposition::Settled(false))
}

pub(super) async fn one_with_cycle_reset<E: Executor>(
    root: &str,
    st: &mut UsUpdateState,
    leg: &UpdateLeg,
    executor: &mut E,
    budget: &mut RunBudget,
    policy: &Policy,
    allow_cycle_reset: bool,
) -> Result<Disposition> {
    let id = key(leg);
    let manual = st.inflight.as_ref().filter(|item| key(&item.leg) == id)
        .or_else(|| st.isolated.get(&id))
        .is_some_and(|item| item.state.manual_retry_id.is_some());
    if shutdown_gate::is_shutting_down(root) {
        return Ok(Disposition::Deferred);
    }
    let automatic_pause = shutdown_gate::paused(root)
        || (!manual && shutdown_gate::maintenance_requested(root));
    if (!manual || crate::candle_store::minute_ncnt(&leg.period).is_some()) && automatic_pause {
        st.stopped_because = "collectors_paused".into();
        persist(root, st, budget)?;
        return Ok(Disposition::Deferred);
    }
    // Validate before taking inflight so rejected evidence remains available
    // for diagnosis; neither its key nor its complete flag proves its identity.
    if let Some(item) = st
        .inflight
        .as_ref()
        .filter(|i| key(&i.leg) == id)
        .or_else(|| st.isolated.get(&id))
    {
        anyhow::ensure!(same_coordinate(item, leg), "campaign_coordinate_mismatch");
        anyhow::ensure!(
            !item.state.coverage_state.is_complete() || has_completion_proof(item),
            "campaign_completion_proof_missing"
        );
    }
    let _ledger_permit =
        match crate::series_ledger_store::runtime_write_after_contention(root).await {
            Ok(permit) => permit,
            Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
                let item = st
                    .inflight
                    .as_ref()
                    .filter(|item| key(&item.leg) == id)
                    .or_else(|| st.isolated.get(&id))
                    .cloned()
                    .unwrap_or_else(|| fresh(st, leg));
                return isolate_generation_busy(root, st, leg, budget, item, error.into());
            }
            Err(error) => return Err(error.into()),
        };
    drop(_ledger_permit); // Actual WAL/merge helpers own the physical write permit.

    let mut item = st
        .inflight
        .take()
        .filter(|i| key(&i.leg) == id)
        .or_else(|| st.isolated.get(&id).cloned())
        .unwrap_or_else(|| fresh(st, leg));
    if let Some(execution) = item.policy_retired_execution.take() {
        item.state.execution_state = execution;
    }
    let resuming_busy = item.state.last_error_class == "generation_busy";
    if resuming_busy {
        item.state.last_error_class = item.busy_provider_error.take().unwrap_or_default();
        item.state.next_retry_at = item.busy_provider_retry_at.take();
    }
    let legacy_kis = matches!(
        item.state.execution_state,
        Execution::KisQueued | Execution::KisInflight | Execution::KisRetryWait
    );
    if !legacy_kis
        && leg.completion.is_some()
        && item.state.campaign_id != st.campaign_id
        && item.state.manual_retry_id.is_none()
    {
        // The planner admitted changed missing/closure/storage evidence. The same
        // bucket key must not reuse the previous campaign's terminal budget.
        item = fresh(st, leg);
    }
    if matches!(
        item.state.execution_state,
        Execution::LsInflight | Execution::KisInflight
    ) {
        if let Some(intent) = &item.state.commit_intent {
            let key = leg.security_key.as_deref().or(leg.symbol.security_key.as_deref());
            // `None`: an unresolved `by-id` life has nothing committed; never read the legacy path.
            let committed_path = match leg_collection_csv_path(root, leg) {
                Some(path) => match crate::candle_store::common_engine::is_collection_intent_committed(root, &path, intent) {
                    Ok(true) => Some(path),
                    Ok(false) => None,
                    Err(error)
                        if crate::candle_store::common_engine::is_generation_busy_error(&error) =>
                    {
                        return isolate_generation_busy(root, st, leg, budget, item, error);
                    }
                    Err(error) => return Err(error),
                },
                None => None,
            };
            if let Some(path) = committed_path {
                let proofs = if let Some(plan) = &leg.completion {
                    let (root, symbol, key, period, plan) = (
                        root.to_owned(),
                        leg.symbol.symbol.clone(),
                        key.map(str::to_owned),
                        leg.period.clone(),
                        plan.clone(),
                    );
                    crate::candle_csv::blocking(move || {
                        period_completion::complete(&root, &symbol, key.as_deref(), &period, &plan)
                    })
                    .await?
                } else {
                    committed_target_proofs_keyed_async(
                        root,
                        &leg.period,
                        &leg.symbol.symbol,
                        key,
                        &leg.target_date,
                    )
                    .await?
                };
                let kis = item.state.execution_state == Execution::KisInflight;
                item.state.coverage_state = if kis {
                    Coverage::CompleteKis
                } else {
                    Coverage::CompleteLs
                };
                if !kis {
                    item.supply_windows = supply_retry_plan(root, leg, &item.supply_windows)?
                        .map_or_else(Vec::new, |p| p.windows);
                    if item.supply_windows.iter().any(|w| w.missing_slots > 0) {
                        item.state.coverage_state = Coverage::SupplyUnavailable;
                        item.state.was_isolated = true;
                        item.state.next_retry_at =
                            Some((Utc::now() + Duration::days(7)).to_rfc3339());
                    }
                }
                if !kis
                    && leg.period == "D"
                    && crate::candle_csv::read_async(path.clone()).await?.iter().any(|r| {
                        r.candle.volume == 0.0
                            && chrono::DateTime::from_timestamp(r.candle.ts, 0)
                                .is_some_and(|at| at.date_naive().to_string() == leg.target_date)
                    })
                {
                    item.state.coverage_state = Coverage::NoTradeProved;
                    st.daily_no_trade_skips
                        .push(format!("{}:{}", leg.symbol.symbol, leg.target_date));
                }
                item.state.execution_state = Execution::Settled;
                if crate::provider_bad_rows::path(root).try_exists()? {
                    let gaps=update_provider_gaps(root, &leg.symbol.symbol, &leg.period, &leg.target_date, leg.daily_back_days, leg.completion.as_ref())?;
                    if gaps.unhandled+gaps.excluded>0 {
                        item.state.coverage_state=if gaps.unhandled>0 {Coverage::ProviderGapUnhandled} else {Coverage::ProviderGapExcluded};
                        item.state.provider_bad_rows=gaps.item_ids;item.state.provider_gap_unhandled_count=gaps.unhandled;item.state.provider_gap_excluded_count=gaps.excluded;
                    }
                }
                item.state.proof_ids = proofs;
                item.state.source = if kis { "kis" } else { "ls" }.into();
                let complete = item.state.coverage_state.is_complete();
                st.isolated.insert(id.clone(), item.clone());
                persist(root, st, budget)?;
                return Ok(Disposition::Settled(complete));
            }
        }
    }
    // Preserve committed legacy WAL results above. A pending KIS state has
    // no executable leg, even when its old retry time or budget blocks sends.
    if legacy_kis {
        mark_missing_terminal(&mut item);
        isolate_weekend_queue(root, leg, "provider_attempts_exhausted")?;
        st.isolated.insert(id, item);
        persist(root, st, budget)?;
        return Ok(Disposition::Settled(false));
    }
    if item.state.manual_retry_id.is_some() && item.state.coverage_state == Coverage::TargetRemoved {
        item.state.coverage_state = Coverage::MissingRetryable;
    }
    if item.state.coverage_state.is_complete() {
        return Ok(Disposition::Settled(true));
    }
    if minute_refused(root, leg) {
        return persist_retired_minute(root, st, item, budget);
    }
    // PLAN-v0.3 §3.3 레그 직전 판정: 수집 대상에서 빠졌거나 휴지통이면 공급자를 부르지
    // 않고 `target_removed` 로 정산한다(분모에 남고 동결 계획·해시는 그대로).
    if let Some(proof) = item.state.manual_retry_id.is_none().then(|| super::us_leg_removed(root, &leg.symbol.symbol)).flatten() {
        item.state.execution_state = Execution::Settled;
        item.state.coverage_state = Coverage::TargetRemoved;
        item.state.source = String::new();
        item.state.last_error_class = "target_removed".into();
        item.state.next_retry_at = None;
        item.state.proof_ids = vec![proof];
        item.state.last_seen_at = Utc::now().to_rfc3339();
        // 빠짐은 해결이 아니다 — 해결 시각을 찍지 않는다.
        item.state.resolved_at = None;
        st.isolated.insert(id, item);
        persist(root, st, budget)?;
        return Ok(Disposition::Settled(true));
    }
    // Policy correction or a newly committed canonical observation is a
    // durable recovery signal, independent of the ordinary seven-day timer.
    let supply_changed =
        if item.state.execution_state == Execution::Settled && !item.supply_windows.is_empty() {
            supply_retry_plan(root, leg, &item.supply_windows)?
                .is_none_or(|plan| plan.changed_evidence || plan.missing_in_policy == 0)
        } else {
            false
        };
    // The active manual command owns the persisted one-send cycle even after a
    // crash changes coverage to MissingRetryable. A consumed budget (0) must
    // therefore prevent another LS send on resume rather than restoring the
    // ordinary retry policy.
    let one_ls_attempt_only = leg.period == "Y" && item.state.manual_retry_id.is_some();
    if item.state.execution_state == Execution::Settled && !resuming_busy {
        if item
            .state
            .next_retry_at
            .as_deref()
            .is_some_and(|at| !retry_due_at(at, Utc::now().timestamp()) && !supply_changed)
        {
            return Ok(Disposition::Settled(false));
        }
        if !allow_cycle_reset {
            st.isolated.insert(id, item);
            persist(root, st, budget)?;
            return Ok(Disposition::Settled(false));
        }
        if item.state.manual_retry_id.is_none() {
            if let Some(plan) = supply_retry_plan(root, leg, &item.supply_windows)? {
                item.supply_windows = plan.windows;
                if plan.missing_in_policy > 0
                    && plan.missing_outside_policy == 0
                    && !plan.changed_evidence
                {
                    // Preserve the due coordinate and its expected slots. A
                    // later policy revision or canonical observation reopens it.
                    st.isolated.insert(id, item);
                    persist(root, st, budget)?;
                    return Ok(Disposition::Settled(false));
                }
            } else {
                // A corrected policy can remove the whole window. The old
                // persisted evidence must not classify the next LS result.
                item.supply_windows.clear();
            }
        }
        resume_weekend_queue(root, leg, "explicit_updater_retry")?;
        item.state.ls_attempts = 0;
        item.state.kis_attempts = 0;
        item.state.execution_state = Execution::Queued;
        item.state.next_retry_at = None;
    }

    loop {
        let shutting_down = shutdown_gate::is_shutting_down(root);
        let paused = (item.state.manual_retry_id.is_none()
            || crate::candle_store::minute_ncnt(&leg.period).is_some())
            && (shutdown_gate::paused(root)
                || (item.state.manual_retry_id.is_none() && shutdown_gate::maintenance_requested(root)));
        if shutting_down || paused {
            st.inflight = Some(item);
            if !shutting_down {
                st.stopped_because = "collectors_paused".into();
            }
            persist(root, st, budget)?;
            return Ok(Disposition::Deferred);
        }
        if minute_refused(root, leg) {
            return persist_retired_minute(root, st, item, budget);
        }
        let wait = item
            .state
            .next_retry_at
            .as_deref()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
            .and_then(|at| (at.with_timezone(&Utc) - retry_now()).to_std().ok())
            .unwrap_or_default();
        update_metrics::retry_wait(wait, !policy.permits(wait));
        // Persist the complete retry cycle before returning the worker's
        // admission slot. The scheduler revisits it after fresh coordinates;
        // no attempt or commit intent is reset while waiting.
        if !wait.is_zero()
            && parallel_update::active()
            && !budget.exhausted()
            && policy.permits(StdDuration::ZERO)
        {
            st.isolated.insert(id, item);
            persist(root, st, budget)?;
            return Ok(Disposition::RetryWait);
        }
        if budget.exhausted() || !policy.permits(wait) {
            retry_weekend_queue(
                root,
                leg,
                item.state.next_retry_at.as_deref(),
                if budget.exhausted() {
                    "updater_budget_deferred"
                } else {
                    "updater_window_deferred"
                },
            )?;
            st.inflight = Some(item);
            st.stopped_because = if budget.exhausted() {
                "runaway_guard"
            } else {
                "window_exceeded"
            }
            .into();
            persist(root, st, budget)?;
            return Ok(Disposition::Deferred);
        }
        if !wait.is_zero() {
            let _timer = update_metrics::timer(update_metrics::Phase::Backoff);
            tokio::select! {
                _ = shutdown_gate::wait_for_shutdown(root) => {},
                _ = tokio::time::sleep(wait.min(StdDuration::from_secs(1))) => {}
            }
            continue; // Recheck the durable stop latch without consuming an attempt.
        }
        if let Some(reason) = parallel_update::stop_reason() {
            st.stopped_because = reason;
            st.inflight = Some(item);
            persist(root, st, budget)?;
            return Ok(Disposition::Breaker);
        }
        item.state.next_retry_at = None;
        let limit = if one_ls_attempt_only {
            1
        } else if matches!(
            item.state.last_error_class.as_str(),
            "provider_transient" | "credential_unavailable"
        ) {
            3
        } else {
            2
        };
        if item.state.ls_attempts >= limit {
            item.state.source = "ls".into();
            mark_missing_terminal(&mut item);
            isolate_weekend_queue(root, leg, "provider_attempts_exhausted")?;
            st.isolated.insert(id, item);
            persist(root, st, budget)?;
            return Ok(Disposition::Settled(false));
        }
        // Reserve physical LS transport allowance before persisting the send
        // intent. Reopening a command after a crash never restores reservations.
        let before_send = item.clone();
        let mut physical_cap = None;
        if item.state.manual_retry_id.is_some() {
            let total = item.state.manual_retry_total_remaining.unwrap_or(0);
            let ls_left = item.state.manual_retry_ls_remaining.unwrap_or(0);
            let reserve = total.min(ls_left).min(if one_ls_attempt_only { 1 } else { 8 });
            if reserve == 0 {
                st.inflight = Some(item);
                st.stopped_because = "manual_retry_budget_exhausted".into();
                persist(root, st, budget)?;
                return Ok(Disposition::Deferred);
            }
            item.state.manual_retry_total_remaining = Some(total - reserve);
            item.state.manual_retry_ls_remaining = Some(ls_left - reserve);
            physical_cap = Some(reserve);
        }
        item.state.ls_attempts += 1;
        if one_ls_attempt_only {
            item.state.manual_retry_ls_budget = 0;
        }
        item.state.execution_state = Execution::LsInflight;
        crate::candle_store::common_engine::issue_commit_intent(&mut item.state.commit_intent);
        st.inflight = Some(item.clone());
        persist(root, st, budget)?; // inability to preserve intent means no provider call
        update_metrics::execution(false);
        let execution_timer = update_metrics::timer(update_metrics::Phase::Executor);
        let result = MINUTE_WALK.scope(
            (before_send.minute_resume.clone(), policy.deadline),
            collection_gate::with_deadline(
                policy.deadline,
                crate::candle_wal::collection_scope(
                    item.state.commit_intent.clone().unwrap_or_default(),
                    executor.execute(
                        leg,
                        Provider::Ls,
                        budget,
                        if one_ls_attempt_only {
                            Some(physical_cap.unwrap_or(1).min(1))
                        } else {
                            physical_cap
                        },
                    ),
                ),
            ),
        )
        .await
        .and_then(|outcome| {
            anyhow::ensure!(
                (outcome.stored_rows > 0 && !outcome.proof_ids.is_empty()) || outcome.provider_gaps.unhandled+outcome.provider_gaps.excluded>0,
                "ls_no_data_without_proof: executor returned no committed target"
            );
            Ok(outcome)
        });
        drop(execution_timer);
        if result.as_ref().err().is_some_and(|e| e.is::<collection_gate::CollectorsPaused>() || e.is::<shutdown_gate::ShuttingDown>()) {
            // The gate rejected before transport: keep the prior retry budget
            // and commit intent, including manual retry reservations.
            st.inflight = Some(before_send);
            if !shutdown_gate::is_shutting_down(root) {
                st.stopped_because = "collectors_paused".into();
            }
            persist(root, st, budget)?;
            return Ok(Disposition::Deferred);
        }
        if let Some(deferred) = result.as_ref().err().and_then(|error| error.downcast_ref::<MinuteWalkDeferred>()) {
            let mut continuation = before_send.clone();
            continuation.state.manual_retry_total_remaining = item.state.manual_retry_total_remaining;
            continuation.state.manual_retry_ls_remaining = item.state.manual_retry_ls_remaining;
            continuation.minute_resume = Some(deferred.resume.clone());
            if deferred.policy_retired {
                return persist_retired_minute(root, st, continuation, budget);
            }
            // A bounded slice traversed part of the same provider walk.
            // Its call budget was charged; it did not consume a failure retry.
            st.inflight = Some(continuation);
            persist(root, st, budget)?;
            return Ok(Disposition::Deferred);
        }
        if result.as_ref().err().is_some_and(|error| error.is::<MinuteCollectionUnavailable>()) {
            return persist_retired_minute(root, st, before_send, budget);
        }
        st.inflight = None;
        if let Some(target) = executor
            .observation_target()
            .filter(|t| leg.period == "D" && *t != leg.target_date)
        {
            if result.as_ref().is_ok_and(|o| o.observed_target_stored) {
                st.daily_retries
                    .retain(|entry| entry.symbol != leg.symbol.symbol || entry.trading_date != target);
                if parallel_update::active() {
                    st.resolved_daily_retries
                        .push((leg.symbol.symbol.clone(), target.to_string()));
                }
            } else {
                let error = result.as_ref().err().map(ToString::to_string);
                upsert_daily_retry(
                    st,
                    &leg.symbol,
                    target,
                    result.as_ref().is_ok_and(|o| o.observed_target_row),
                    error.as_deref(),
                    Utc::now().timestamp(),
                );
            }
        }
        match result {
            Ok(outcome) => {
                item.supply_windows = supply_retry_plan(root, leg, &item.supply_windows)?
                    .map_or_else(Vec::new, |plan| plan.windows);
                item.state.execution_state = Execution::Settled;
                item.state.provider_bad_rows=outcome.provider_gaps.item_ids.clone();
                item.state.provider_gap_unhandled_count=outcome.provider_gaps.unhandled;
                item.state.provider_gap_excluded_count=outcome.provider_gaps.excluded;
                item.state.coverage_state = if outcome.provider_gaps.unhandled>0 {
                    Coverage::ProviderGapUnhandled
                } else if outcome.provider_gaps.excluded>0 {Coverage::ProviderGapExcluded
                } else if outcome.verified_target_zero_volume {
                    Coverage::NoTradeProved
                } else if item
                        .supply_windows
                        .iter()
                        .any(|window| window.missing_slots > 0)
                {
                    Coverage::SupplyUnavailable
                } else {
                    Coverage::CompleteLs
                };
                item.state.source = "ls".into();
                item.state.proof_ids = outcome.proof_ids;
                item.state.resolved_at = item
                    .state
                    .coverage_state
                    .is_complete()
                    .then(|| Utc::now().to_rfc3339());
                if item.state.coverage_state.is_complete()
                    && (item.state.basis_change.is_some()
                        || matches!(
                            item.state.last_error_class.as_str(),
                            "basis_mismatch" | "period_reset_receiving"
                        ))
                {
                    item.state.basis_change = None;
                    item.state.last_error_class.clear();
                    item.state.last_error.clear();
                }
                item.busy_retry_count = 0;
                if item.state.coverage_state == Coverage::SupplyUnavailable {
                    item.state.next_retry_at = Some((Utc::now() + Duration::days(7)).to_rfc3339());
                    item.state.was_isolated = true;
                    item.state.last_error_class = "supply_unavailable".into();
                }
                if outcome.verified_target_zero_volume {
                    st.daily_no_trade_skips
                        .push(format!("{}:{}", leg.symbol.symbol, leg.target_date));
                }
                let complete = item.state.coverage_state.is_complete();
                if item.state.was_isolated || item.state.manual_retry_id.is_some() || parallel_update::active() {
                    st.isolated.insert(id.clone(), item);
                } else {
                    st.isolated.remove(&id);
                }
                if !complete {
                    isolate_weekend_queue(root, leg, "supply_unavailable")?;
                } else {
                    complete_weekend_queue(root, leg)?;
                }
                persist(root, st, budget)?;
                return Ok(Disposition::Settled(complete));
            }
            Err(error) => {
                let generation_busy =
                    crate::candle_store::common_engine::is_generation_busy_error(&error);
                if generation_busy {
                    return isolate_generation_busy(root, st, leg, budget, item, error);
                }
                if error
                    .downcast_ref::<crate::series_ledger_store::StoreError>()
                    .is_some()
                {
                    update_metrics::updater_error("storage_pending", None);
                    st.inflight = Some(item);
                    return Err(error);
                }
                if error
                    .to_string()
                    .contains("target minute walk missing or incomplete")
                {
                    if let Some(plan) = supply_retry_plan(root, leg, &item.supply_windows)? {
                        item.supply_windows = plan.windows;
                        if plan.missing_in_policy > 0 && plan.missing_outside_policy == 0 {
                            item.state.execution_state = Execution::Settled;
                            item.state.coverage_state = Coverage::SupplyUnavailable;
                            item.busy_retry_count = 0;
                            item.state.next_retry_at =
                                Some((Utc::now() + Duration::days(7)).to_rfc3339());
                            item.state.was_isolated = true;
                            item.state.last_error_class = "supply_unavailable".into();
                            item.state.last_error.clear();
                            st.isolated.insert(id, item);
                            persist(root, st, budget)?;
                            return Ok(Disposition::Settled(false));
                        }
                    } else {
                        item.supply_windows.clear();
                    }
                }
                let error = classify_attempt_error(Provider::Ls, error);
                item.busy_retry_count = 0;
                update_metrics::updater_error(&error.error_class, error.retry_after_secs);
                st.errors += 1;
                item.state.was_isolated = true;
                let now = Utc::now().to_rfc3339();
                crate::basis_change::record_attempt(
                    &mut item.state,
                    &error.error_class,
                    error.basis_change.as_ref(),
                    &now,
                );
                item.state.last_error_class = error.error_class.clone();
                item.state.last_error = error.message;
                item.state.last_seen_at = now;
                item.state.proof_ids.extend(error.proof_ids);
                item.state.coverage_state = if error.kind == ErrorKind::RecoveryConflict {
                    Coverage::RecoveryConflict
                } else {
                    Coverage::MissingRetryable
                };
                item.state.execution_state = Execution::LsRetryWait;
                item.state.source = "ls".into();
                item.state.resolved_at = None;
                if error.error_class == "basis_mismatch" && leg.period == "D" {
                    let key = leg
                        .security_key
                        .as_deref()
                        .or(leg.symbol.security_key.as_deref());
                    if let Err(error) =
                        crate::candle_store::basis_reimport::enqueue_from_state(
                            root,
                            &item.state,
                            key,
                        )
                    {
                        tracing::warn!(
                            error = %error.to_string().chars().take(160).collect::<String>(),
                            "basis automatic reimport enqueue failed; safety net will retry"
                        );
                    }
                }
                st.failed_legs.push(id.clone());
                if error.kind == ErrorKind::Global {
                    // A new safe run may retry a repaired credential; unvisited
                    // coordinates have consumed no attempts. Never fan out to KIS.
                    item.state.next_retry_at =
                        Some((Utc::now() + Duration::seconds(60)).to_rfc3339());
                    retry_weekend_queue(
                        root,
                        leg,
                        item.state.next_retry_at.as_deref(),
                        "provider_breaker",
                    )?;
                    st.isolated.insert(id, item);
                    st.stopped_because = "provider_breaker".into();
                    persist(root, st, budget)?;
                    return Ok(Disposition::Breaker);
                }
                let attempts = item.state.ls_attempts;
                // Keep ambiguous/empty responses on their existing retry policy.
                // Only explicit, deterministic validation failures skip backoff.
                let deterministic_rejection = error.kind == ErrorKind::Deterministic
                    && matches!(
                        error.error_class.as_str(),
                        "integrity_rejected"
                            | "nonpositive_price"
                            | "basis_mismatch"
                            | "label_unverified"
                    );
                let retry_limit = if deterministic_rejection || one_ls_attempt_only {
                    1
                } else if error.kind == ErrorKind::Transient {
                    3
                } else {
                    2
                };
                if attempts < retry_limit {
                    let delay = policy.delays[(attempts.saturating_sub(1) as usize).min(1)]
                        .max(StdDuration::from_secs(error.retry_after_secs.unwrap_or(0)));
                    item.state.next_retry_at =
                        Some((retry_now() + Duration::from_std(delay)?).to_rfc3339());
                } else if error.kind == ErrorKind::RecoveryConflict {
                    item.state.execution_state = Execution::Settled;
                    item.state.coverage_state = Coverage::RecoveryConflict;
                    item.state.next_retry_at = None;
                } else {
                    mark_missing_terminal(&mut item);
                }
                let settled = item.state.execution_state == Execution::Settled;
                if settled {
                    isolate_weekend_queue(root, leg, "provider_attempts_exhausted")?;
                } else if item.state.next_retry_at.is_some() {
                    retry_weekend_queue(
                        root,
                        leg,
                        item.state.next_retry_at.as_deref(),
                        "updater_retry_wait",
                    )?;
                }
                st.isolated.insert(id.clone(), item.clone());
                persist(root, st, budget)?; // isolation precedes cursor progress
                if settled {
                    return Ok(Disposition::Settled(false));
                }
            }
        }
    }
}

/// Upgrade progress meaning, never frozen membership. Persisting the queue and
/// corrected done together makes the legacy downgrade crash-idempotent.
pub(super) fn admit_regular_zero_scope(st: &mut UsUpdateState, legs: &[UpdateLeg]) -> Result<()> {
    anyhow::ensure!(st.next_leg <= legs.len(), "campaign_cursor_out_of_range");
    if !st.regular_zero_rechecks.is_empty()
        || !st.regular_zero_scope_checked && !st.daily_no_trade_skips.is_empty()
    {
        if let Some(denominator) = &st.denominator {
            anyhow::ensure!(
                denominator.coordinates_count == legs.len()
                    && denominator.coordinates_hash
                        == crate::calendar_contract::hash(&serde_json::to_vec(legs)?),
                "campaign_denominator_mismatch"
            );
        }
        let mut pending = HashSet::new();
        for id in &st.regular_zero_rechecks {
            let item = st
                .isolated
                .get(id)
                .ok_or_else(|| anyhow!("campaign_regular_zero_recheck_missing"))?;
            anyhow::ensure!(
                pending.insert(id)
                    && key(&item.leg) == *id
                    && legs.iter().take(st.next_leg).any(|leg| {
                        let mut leg = leg.clone();
                        if leg.target_date.is_empty() {
                            leg.target_date = st.target_date.clone();
                        }
                        if leg.bucket_id.is_empty() {
                            leg.bucket_id = leg.target_date.clone();
                        }
                        key(&leg) == *id
                            && crate::candle_store::minute_ncnt(&leg.period).is_some()
                            && same_coordinate(item, &leg)
                    }),
                "campaign_regular_zero_recheck_mismatch"
            );
        }
    }
    if st.regular_zero_scope_checked {
        return Ok(());
    }
    let mut revisit = Vec::new();
    for original in legs.iter().take(st.next_leg) {
        let mut leg = original.clone();
        if leg.target_date.is_empty() {
            leg.target_date = st.target_date.clone();
        }
        if leg.bucket_id.is_empty() {
            leg.bucket_id = leg.target_date.clone();
        }
        if crate::candle_store::minute_ncnt(&leg.period).is_none()
            || !st
                .daily_no_trade_skips
                .contains(&format!("{}:{}", leg.symbol.symbol, leg.target_date))
        {
            continue;
        }
        let id = key(&leg);
        // The old shortcut never wrote an Isolation. Independent completed
        // coordinates with their own proofs must survive the daily downgrade.
        if let Some(item) = st.isolated.get(&id) {
            anyhow::ensure!(same_coordinate(item, &leg), "campaign_coordinate_mismatch");
            if has_completion_proof(item) {
                continue;
            }
        }
        revisit.push((id, leg));
    }
    anyhow::ensure!(
        st.done >= revisit.len(),
        "campaign_completed_count_inconsistent"
    );
    st.done -= revisit.len();
    for (id, leg) in revisit {
        let mut item = st.isolated.remove(&id).unwrap_or_else(|| fresh(st, &leg));
        if item.state.coverage_state.is_complete() {
            item = fresh(st, &leg);
        }
        item.state.was_isolated = true;
        st.isolated.insert(id.clone(), item);
        st.regular_zero_rechecks.push(id);
    }
    st.regular_zero_scope_checked = true;
    if !st.regular_zero_rechecks.is_empty() {
        // A legacy crash may also have left the unvisited ordinary member in
        // flight. Keep that exact intent/attempt count in the existing durable
        // isolation map before the single inflight slot is used for a recheck.
        if let Some(mut item) = st.inflight.take() {
            item.state.was_isolated = true;
            st.isolated.insert(key(&item.leg), item);
        }
        st.coverage_complete = false;
        st.execution_settled = false;
        st.resume_pending = true;
    }
    Ok(())
}

/// One summary per invocation, with deltas rather than cumulative campaign counts.
/// The actual wall-clock window and policy allowance are intentionally separate:
/// preparation time or a late restart must remain visible in diagnostics.
pub(super) async fn run<E: Executor>(
    root: &str,
    st: &mut UsUpdateState,
    legs: &[UpdateLeg],
    executor: &mut E,
    budget: &mut RunBudget,
    policy: &Policy,
) -> Result<()> {
    let start = Utc::now();
    let before = (st.next_leg, st.done, st.errors, budget.used);
    let preparation_ms = chrono::DateTime::parse_from_rfc3339(&st.started_at)
        .ok()
        .map(|at| (start - at.with_timezone(&Utc)).num_milliseconds().max(0));
    let policy_ms = policy
        .deadline
        .map(|end| end.saturating_duration_since(Instant::now()).as_millis() as u64);
    // NB1: 창 제한이 없으면 남은 시간도 없다(0 = 기한 없음).
    let available_ms = policy_ms.unwrap_or(0);
    let state_file_bytes = update_metrics::state_file_bytes(root);
    tracing::info!(event = "us_update_run_start", schema = 1,
        state_file_bytes, state_file_size_known = state_file_bytes.is_some(),
        started_at = %start.to_rfc3339(), invocation_started_at = %st.started_at,
        campaign_id = %st.campaign_id, target_date = %st.target_date,
        available_ms, policy_ms, preparation_ms, next_leg = st.next_leg, legs_total = legs.len());
    let (result, metrics) =
        update_metrics::scope(run_inner(root, st, legs, executor, budget, policy)).await;
    if let Err(error) = &result {
        // Pre-run admission remains mutation-free. Active failures retain the
        // original intent and cannot silently look finished or lose redo.
        if st.running {
            st.resume_pending = true;
            st.stopped_because = format!("update_failed:{error:#}");
            st.finished_at = Some(Utc::now().to_rfc3339());
            if st.period_only {
                // The period resume contract reads resume_pending, not running;
                // a failed period slice must not leave a stale running=true.
                st.running = false;
            }
            if let Err(checkpoint_error) = persist_failure(root, st) {
                tracing::error!("us update failure checkpoint unavailable: {checkpoint_error:#}");
            }
        }
    }
    let stop_code = match st.stopped_because.as_str() {
        "window_exceeded" => "window_exceeded",
        "provider_breaker" => "provider_breaker",
        "runaway_guard" => "runaway_guard",
        "manual_retry_budget_exhausted" => "manual_retry_budget_exhausted",
        "boundary_wait_calendar" => "boundary_wait_calendar",
        "finished" => "finished",
        "partial_failures" => "partial_failures",
        _ => "other",
    };
    let state_file_bytes = update_metrics::state_file_bytes(root);
    tracing::info!(event = "us_update_run_end", schema = 1,
        state_file_bytes, state_file_size_known = state_file_bytes.is_some(),
        started_at = %start.to_rfc3339(),
        // 기한 없는 정책(NB1)이면 deadline 은 "none" 이다(시작 시각으로 쓰지 않는다).
        deadline = %policy_ms.map_or_else(|| "none".to_string(), |_| (start + Duration::milliseconds(available_ms as i64)).to_rfc3339()),
        available_ms, policy_ms, preparation_ms, stop_code, metrics = %serde_json::to_string(&metrics).expect("numeric metrics"),
        cursor_delta = st.next_leg.saturating_sub(before.0),
        completed_delta = st.done.saturating_sub(before.1),
        errors_delta = st.errors.saturating_sub(before.2),
        calls_delta = budget.used.saturating_sub(before.3),
        next_leg = st.next_leg, legs_total = legs.len(),
        unresolved = st.unresolved_count, pending_rechecks = st.regular_zero_rechecks.len(),
        inflight = st.inflight.is_some(), execution_settled = st.execution_settled,
        provider_breaker = st.stopped_because == "provider_breaker", failed = result.is_err());
    if st.unresolved_count > 0 || st.stopped_because == "provider_breaker" {
        tracing::warn!(event = "us_update_unresolved_summary", schema = 1,
            campaign_id = %st.campaign_id, unresolved = st.unresolved_count,
            provider_breaker = st.stopped_because == "provider_breaker");
    }
    result
}

/// Patch the last durable checkpoint, not the partially mutated working state.
/// In particular, running remains the boot-resume signal and inflight retains
/// its reserved attempts even if a later queue I/O failed after take()/settle.
fn persist_failure(root: &str, st: &UsUpdateState) -> Result<()> {
    let path = native_update_path(root, st.period_only);
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let fields = saved
        .as_object_mut()
        .ok_or_else(|| anyhow!("us update checkpoint is not an object"))?;
    fields.insert("stopped_because".into(), st.stopped_because.clone().into());
    fields.insert("finished_at".into(), serde_json::to_value(&st.finished_at)?);
    fields.insert("resume_pending".into(), true.into());
    fields.insert("running".into(), st.running.into());
    crate::backfill_util::write_atomic(&path, &serde_json::to_string(&saved)?)
}

async fn run_inner<E: Executor>(
    root: &str,
    st: &mut UsUpdateState,
    legs: &[UpdateLeg],
    executor: &mut E,
    budget: &mut RunBudget,
    policy: &Policy,
) -> Result<()> {
    let _campaign = match crate::candle_store::collection_gate::us_campaign(
        root, Some(legs.iter().map(|l| l.symbol.symbol.clone()).collect()),
    ) {
        Ok(campaign) => campaign,
        Err(error) if error.is::<shutdown_gate::ShuttingDown>() => return Ok(()),
        Err(error) => {
            // The outer daily admission already consumed the scheduled flag.
            // Requeue before returning without a durable running checkpoint.
            if !st.period_only { DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst); }
            return Err(error);
        }
    };
    let _ledger_permit =
        match crate::series_ledger_store::runtime_write_after_contention(root).await {
            Ok(permit) => permit,
            Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
                if !st.period_only { DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst); }
                tracing::warn!("us campaign admission deferred: {error}");
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
    drop(_ledger_permit);
    admit_regular_zero_scope(st, legs)?;
    let parallel_eligible = executor.fork().is_some()
        && st.regular_zero_rechecks.is_empty()
        && native_update_path(root, st.period_only).exists();
    let resumable_period_on_disk = parallel_eligible
        && st.period_only
        && st.resume_pending
        && !st.campaign_id.is_empty()
        && st.journal.campaign == st.campaign_id
        && st.legs_total == legs.len()
        && st.inflight.is_none();
    // Upgrade the legacy single intent before fair carry retries can take it.
    // Parallel checkpoints keep every active coordinate in the keyed map.
    if executor.fork().is_some() {
        if let Some(item) = st.inflight.take() {
            st.isolated.insert(key(&item.leg), item);
        }
    }
    st.running = true;
    st.legs_total = legs.len();
    st.stopped_because.clear();
    st.resume_pending = true;
    st.coverage_complete = false;
    let mut entry_persisted = false;
    if !parallel_eligible {
        persist(root, st, budget)?;
        entry_persisted = true;
    }
    let mut recheck_paused = false;
    while let Some(id) = st.regular_zero_rechecks.first().cloned() {
        let leg = st
            .isolated
            .get(&id)
            .ok_or_else(|| anyhow!("campaign_regular_zero_recheck_missing"))?
            .leg
            .clone();
        match one(root, st, &leg, executor, budget, policy).await? {
            Disposition::Settled(complete) => {
                st.done += usize::from(complete);
                st.regular_zero_rechecks.remove(0);
                persist(root, st, budget)?;
            }
            _ => {
                recheck_paused = true;
                break;
            }
        }
    }
    let current: HashSet<_> = legs
        .iter()
        .map(|leg| key(&normalized_legacy_leg(st, leg)))
        .collect();
    // A false journal entry means visited, not complete. Only already visited
    // current members belong in carry retries; unvisited members use dispatch.
    let visited: HashSet<_> = legs
        .iter()
        .take(st.next_leg)
        .map(|leg| key(&normalized_legacy_leg(st, leg)))
        .chain(st.journal.settled.keys().cloned())
        .collect();
    // Carry one() may have checkpointed completion just before termination,
    // leaving the caller's visit marked false. Recover only current campaign
    // members with that explicit uncredited marker: legacy serial completion
    // counts and another campaign's journal are not evidence of a missing credit.
    let mut completion_reconciled = false;
    if st.journal.campaign == st.campaign_id {
        for original in legs {
            let leg = normalized_legacy_leg(st, original);
            let id = key(&leg);
            if st.journal.settled.get(&id) != Some(&false) {
                continue;
            }
            let Some(item) = st.isolated.get(&id) else {
                continue;
            };
            if !item.state.coverage_state.is_complete() {
                continue;
            }
            anyhow::ensure!(same_coordinate(item, &leg), "campaign_coordinate_mismatch");
            anyhow::ensure!(
                has_completion_proof(item),
                "campaign_completion_proof_missing"
            );
            st.journal.settled.insert(id, true);
            st.done += 1;
            completion_reconciled = true;
        }
    }
    if completion_reconciled {
        // One atomic snapshot contains both changes. Another interruption or
        // repeated resume sees either the old false marker or the credited true.
        persist(root, st, budget)?;
        entry_persisted = true;
    }
    let mut retries = Vec::new();
    let mut supply_state_changed = false;
    for (id, item) in &mut st.isolated {
        let policy_resumed = item.policy_retired_execution.is_some() && !minute_refused(root, &item.leg);
        if item.policy_retired_execution.is_some() && !policy_resumed {
            continue;
        }
        let resumable = policy_resumed || item.state.last_error_class == "generation_busy"
            || item.state.execution_state != Execution::Settled;
        if (matches!(item.leg.period.as_str(), "W" | "M" | "Y") && !resumable)
            || (current.contains(id) && (!resumable || !visited.contains(id)))
            || item.state.coverage_state.is_complete()
        {
            continue;
        }
        let timer_due = item
            .state
            .next_retry_at
            .as_deref()
            .is_some_and(|at| retry_due_at(at, Utc::now().timestamp()));
        let recovery = if !item.supply_windows.is_empty() {
            supply_retry_plan(root, &item.leg, &item.supply_windows)?
                .is_none_or(|plan| plan.changed_evidence || plan.missing_in_policy == 0)
        } else {
            false
        };
        // A Busy record without a timer and a resumed provider intent are due
        // once. WAL reconciliation inside one() always precedes a new send.
        let resume_due = policy_resumed || (resumable && item.state.next_retry_at.is_none());
        if !timer_due && !recovery && !resume_due {
            continue;
        }
        if !policy_resumed && item.state.execution_state == Execution::Settled && item.state.manual_retry_id.is_none()
        {
            if let Some(plan) = supply_retry_plan(root, &item.leg, &item.supply_windows)? {
                if plan.missing_in_policy > 0
                    && plan.missing_outside_policy == 0
                    && !plan.changed_evidence
                {
                    item.supply_windows = plan.windows;
                    supply_state_changed = true;
                    continue;
                }
            }
        }
        let retry_at = item
            .state
            .next_retry_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map_or(i64::MIN, |at| at.timestamp_millis());
        let last_seen_at = chrono::DateTime::parse_from_rfc3339(&item.state.last_seen_at)
            .map_or(i64::MIN, |at| at.timestamp_millis());
        retries.push((retry_at, last_seen_at, id.clone(), item.leg.clone()));
    }
    if supply_state_changed {
        persist(root, st, budget)?;
        entry_persisted = true;
    }
    retries.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
    if !recheck_paused && executor.fork().is_some() {
        let mut changed = false;
        for original in legs.iter().skip(st.next_leg) {
            let leg = normalized_legacy_leg(st, original);
            let id = key(&leg);
            if !minute_refused(root, &leg)
                || (st.journal.campaign == st.campaign_id && st.journal.settled.contains_key(&id))
            {
                continue;
            }
            let mut item = st.isolated.get(&id).cloned().unwrap_or_else(|| fresh(st, &leg));
            if item.state.commit_intent.is_some() || item.state.coverage_state.is_complete() {
                continue; // reconcile existing receipts before retiring a send
            }
            if st.journal.campaign != st.campaign_id {
                st.journal = parallel_update::Journal {
                    campaign: st.campaign_id.clone(),
                    ..Default::default()
                };
                parallel_update::prune_resolved_prior_campaign_isolated(st);
            }
            retire_minute(&mut item);
            st.isolated.insert(id.clone(), item);
            st.journal.settled.insert(id, false);
            changed = true;
        }
        if changed {
            parallel_update::project(st, legs);
            persist(root, st, budget)?;
            entry_persisted = true;
        }
    }
    let parallel = !recheck_paused && executor.fork().is_some() && st.stopped_because.is_empty();
    // Serial executors keep a bounded pre-slot: with several slots the carried
    // backlog gets about half of them every run, and a single slot alternates the
    // two lanes across runs. Production/parallel executors instead hand the
    // carried coordinates to the parallel scheduler below, so both lanes share
    // the same worker pool and a large backlog cannot run ahead of current work.
    if !parallel && !recheck_paused && st.stopped_because.is_empty() && !budget.exhausted()
        && policy.permits(StdDuration::ZERO)
        && legs.get(st.next_leg).is_some_and(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
    {
        let mut carry_indices: Vec<usize> = retries.iter().enumerate()
            .filter(|(_, (_, _, id, leg))| {
                !current.contains(id) && crate::candle_store::minute_ncnt(&leg.period).is_some()
                    && !minute_refused(root, leg)
            })
            .map(|(index, _)| index)
            .collect();
        carry_indices.sort_by_key(|index| minute_order_key(&retries[*index].3));
        let next = carry_indices.partition_point(|index| {
            minute_order_key(&retries[*index].3) <= st.minute_rotation_cursor
        });
        carry_indices.rotate_left(next);
        let slots = if budget.limited {
            budget.remaining.max(0) as usize
        } else {
            carry_indices.len()
        };
        let take = if slots <= 1 {
            let take = usize::from(st.carry_minute_first);
            st.carry_minute_first = !st.carry_minute_first;
            take
        } else {
            (slots / 2).max(1)
        }.min(carry_indices.len());
        if take > 0 {
            let chosen: Vec<(String, UpdateLeg)> = carry_indices.into_iter().take(take)
                .map(|index| (retries[index].2.clone(), retries[index].3.clone()))
                .collect();
            for (_, leg) in &chosen {
                if shutdown_gate::is_shutting_down(root) || budget.exhausted()
                    || !policy.permits(StdDuration::ZERO)
                {
                    break;
                }
                if let Some(item) = st.inflight.take() {
                    st.isolated.insert(key(&item.leg), item);
                }
                let _coordinate = collection_gate::coordinate(root, leg).lock_owned().await;
                one(root, st, leg, executor, budget, policy).await?;
                if let Some(item) = st.inflight.take() {
                    st.isolated.insert(key(&item.leg), item);
                }
                st.minute_rotation_cursor = minute_order_key(leg);
            }
            let chosen_ids: HashSet<_> = chosen.into_iter().map(|(id, _)| id).collect();
            retries.retain(|(_, _, id, _)| !chosen_ids.contains(id));
            persist(root, st, budget)?;
        }
    }
    if parallel {
        let carry: Vec<(String, UpdateLeg)> = retries.iter()
            .filter(|(_, _, id, leg)| {
                !current.contains(id)
                    && crate::candle_store::minute_ncnt(&leg.period).is_some()
                    && !minute_refused(root, leg)
            })
            .map(|(_, _, id, leg)| (id.clone(), leg.clone()))
            .collect();
        parallel_update::run_incremental(
            root,
            st,
            legs,
            &carry,
            executor,
            budget,
            policy,
            entry_persisted,
            resumable_period_on_disk,
        )
        .await?;
    }
    if !parallel && !entry_persisted {
        persist(root, st, budget)?;
    }
    while !parallel
        && !recheck_paused
        && st.next_leg < legs.len()
        && st.stopped_because != "provider_breaker"
    {
        let leg = normalized_legacy_leg(st, &legs[st.next_leg]);
        // One-time compatibility for G's immutable manifests without per-leg keys.
        st.current = key(&leg);
        let disposition = one(root, st, &leg, executor, budget, policy).await?;
        match disposition {
            Disposition::Settled(complete) => {
                st.done += usize::from(complete);
                st.next_leg += 1;
                st.legs_attempted = st.next_leg;
                st.cursor = next_update_cursor(legs, st.next_leg, &st.cursor);
                persist(root, st, budget)?;
            }
            _ => break,
        }
    }
    // Use any remaining window for bounded serial retries. Parallel runs already
    // scheduled the carried coordinates through the shared worker pool.
    {
        for (_, _, _, leg) in retries.into_iter()
            .filter(|(_, _, id, leg)| {
                !parallel || current.contains(id)
                    || crate::candle_store::minute_ncnt(&leg.period).is_none()
            })
            .take(UPDATE_COLD_RETRY_MAX).take(
            if recheck_paused || !st.stopped_because.is_empty() || st.next_leg < legs.len() {
                0
            } else {
                usize::MAX
            },
        ) {
            if shutdown_gate::is_shutting_down(root) || budget.exhausted() || !policy.permits(StdDuration::ZERO) {
                break;
            }
            let complete =
                one(root, st, &leg, executor, budget, policy).await? == Disposition::Settled(true);
            let id = key(&leg);
            if complete && current.contains(&id) {
                if !st.journal.settled.get(&id).copied().unwrap_or(false) {
                    st.done += 1;
                }
                if st.journal.campaign == st.campaign_id {
                    st.journal.settled.insert(id, true);
                }
                persist(root, st, budget)?;
            }
            if !complete
                && (budget.exhausted()
                    || !policy.permits(StdDuration::ZERO)
                    || st.stopped_because == "provider_breaker")
            {
                break;
            }
        }
    }
    if shutdown_gate::is_shutting_down(root) {
        return persist(root, st, budget);
    }
    st.running = false;
    st.execution_settled = st.next_leg == legs.len() && st.regular_zero_rechecks.is_empty();
    st.resume_pending = !st.execution_settled
        || st.isolated.iter().any(|(id, item)| {
            current.contains(id)
                && !item.state.coverage_state.is_complete()
                && (item.state.last_error_class == "generation_busy"
                    || item.state.execution_state != Execution::Settled)
        })
        || st.inflight.as_ref().is_some_and(|item| {
            current.contains(&key(&item.leg)) && !item.state.coverage_state.is_complete()
        });
    if let Some(leg) = legs.iter().take(st.next_leg).rev()
        .find(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
    {
        st.minute_cursor = minute_order_key(leg);
    }
    st.current.clear();
    // unresolved_count feeds coverage_complete below; compute it without the full
    // checkpoint so the run end writes exactly once.
    crate::candle_trash::checkpoint_scope(|| scrub_retired_update(root, st))?;
    parallel_update::prune_unvisited_superseded_minute_carry(st);
    parallel_update::sync_isolated_summary(st);
    st.coverage_complete = !legs.is_empty()
        && st.execution_settled
        && st.done == legs.len()
        && st.unresolved_count == 0;
    if st.execution_settled {
        st.stopped_because = if st.coverage_complete {
            "finished"
        } else {
            "partial_failures"
        }
        .into();
    }
    st.elapsed_seconds = chrono::DateTime::parse_from_rfc3339(&st.started_at)
        .map(|at| Utc::now().timestamp() - at.timestamp())
        .unwrap_or(0);
    st.finished_at = Some(Utc::now().to_rfc3339());
    persist(root, st, budget)
}

// Historical KIS fixtures exercise read/provenance compatibility only. No production writer.
#[cfg(test)]

async fn seed_legacy_kis_fixture(
    root: &str,
    leg: &UpdateLeg,
    envelope: &Value,
) -> Result<UpdatePeriodOutcome> {
    let _ledger_permit = crate::series_ledger_store::runtime_write_after_contention(root).await?;
    let raw = envelope["raw_response"]
        .as_str()
        .ok_or_else(|| anyhow!("KIS raw_response missing"))?;
    let hash = envelope["response_sha256"]
        .as_str()
        .ok_or_else(|| anyhow!("KIS response hash missing"))?;
    anyhow::ensure!(
        crate::candle_csv::sha(raw.as_bytes()) == hash,
        "KIS response hash mismatch"
    );
    let request = &envelope["request"];
    let gubn = match leg.period.as_str() {
        "D" => "0",
        "W" => "1",
        "M" => "2",
        _ => anyhow::bail!("fallback_unsupported"),
    };
    anyhow::ensure!(
        request["method"] == "GET"
            && request["tr_id"] == "HHDFS76240000"
            && request["path"] == "/uapi/overseas-price/v1/quotations/dailyprice"
            && request["query"]["MODP"] == "1"
            && request["query"]["GUBN"] == gubn
            && request["query"]["EXCD"] == leg.symbol.exchange
            && request["query"]["SYMB"] == leg.symbol.symbol
            && request["query"]["BYMD"] == leg.target_date.replace('-', ""),
        "KIS approved tuple mismatch"
    );
    let payload: Value = serde_json::from_str(raw)?;
    anyhow::ensure!(payload["rt_cd"] == "0", "KIS provider response failed");
    let rows = payload["output2"]
        .as_array()
        .ok_or_else(|| anyhow!("KIS output2 missing"))?;
    let mut bars = vec![];
    for row in rows {
        let date = NaiveDate::parse_from_str(
            row["xymd"]
                .as_str()
                .ok_or_else(|| anyhow!("KIS xymd missing"))?,
            "%Y%m%d",
        )?;
        if leg.completion.is_none() && date.to_string() != leg.target_date {
            continue;
        }
        let number = |key: &str| -> Result<f64> {
            row[key]
                .as_str()
                .ok_or_else(|| anyhow!("KIS {key} missing"))?
                .parse()
                .map_err(Into::into)
        };
        bars.push(Candle::new(
            date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
            number("open")?,
            number("high")?,
            number("low")?,
            number("clos")?,
            number("tvol")?,
        ));
    }
    if leg.completion.is_some() {
        period_completion::check_supplement(root, leg, &bars)?;
    } else {
        anyhow::ensure!(bars.len() == 1, "KIS target row missing or duplicated");
    }
    let proof = crate::candle_ingestion::ProviderProof {
        provider: "kis".into(),
        endpoint_tr: "HHDFS76240000".into(),
        request_date_start: leg.target_date.replace('-', ""),
        request_date_end: leg.target_date.replace('-', ""),
        request_hash: crate::candle_csv::sha(serde_json::to_string(request)?.as_bytes()),
        response_hash: hash.into(),
        raw_response: raw.into(),
        http_status: 200,
        end_proof: Some(crate::candle_ingestion::EndProof::RequestedRangeCovered {
            required_start_date: leg.target_date.replace('-', ""),
            oldest_page_date: leg.target_date.replace('-', ""),
        }),
        ..Default::default()
    };
    crate::candle_provenance::capture(proof);
    let stored_rows = merge_write_source(
        root,
        &leg.period,
        &leg.symbol.symbol,
        &bars,
        "kis:HHDFS76240000",
        true,
    )
    .await?;
    let proof_ids = if let Some(plan) = &leg.completion {
        period_completion::complete(root, &leg.symbol.symbol, leg.symbol.security_key.as_deref(), &leg.period, plan)?
    } else {
        committed_target_proofs_keyed(root, &leg.period, &leg.symbol.symbol, leg.symbol.security_key.as_deref(), &leg.target_date)?
    };
    Ok(UpdatePeriodOutcome {
        stored_rows,
        proof_ids,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use std::collections::BTreeSet;
    use std::sync::atomic::Ordering;
    fn root(label: &str) -> crate::test_temp::TestTempDir {
        let dir = crate::test_temp::TestTempDir::new(&format!("n7b-{label}"));
        // Legacy-coordinate campaign fixtures: keep `LegacyV0` explicit so the
        // D511 empty-store auto-initialization does not move their paths.
        let anchor = dir.to_path_buf().join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        dir
    }
    pub(super) fn leg(i: usize) -> UpdateLeg {
        UpdateLeg {
            security_key: None,
            completion: None,
            symbol: UsSymbol {
                security_key: None,
                symbol: format!("C{i:02}"),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                active: false,
                source: vec!["fixture".into()],
                extra: BTreeMap::new(),
            },
            period: "D".into(),
            tier: UpdateTier::Cold,
            daily_back_days: 33,
            target_date: "2026-09-04".into(),
            bucket_id: "2026-09-04".into(),
        }
    }
    fn weekend_leg(i: usize, period: &str) -> UpdateLeg {
        let mut value = leg(i);
        value.period = period.to_string();
        value.bucket_id =
            crate::weekend_period_queue::logical_bucket_id(period, &value.target_date);
        value
    }
    fn weekend_inside() -> i64 {
        use chrono::TimeZone as _;
        chrono_tz::America::New_York
            .with_ymd_and_hms(2026, 9, 4, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp()
    }
    fn retry_descriptor(
        leg: &UpdateLeg,
        coverage_state: &str,
        attempts_ls: u64,
    ) -> crate::ingestion_coordinates::RetryDescriptor {
        crate::ingestion_coordinates::RetryDescriptor {
            owner: "us_incremental".into(),
            campaign: "fixture-campaign".into(),
            coordinate_id: format!("coord1:{}", "a".repeat(64)),
            revision: format!("rev1:{}", "b".repeat(64)),
            native_key: key(leg),
            target_date: leg.target_date.clone(),
            venue: "regular".into(),
            symbol: leg.symbol.symbol.clone(),
            timeframe: leg.period.clone(),
            bucket_id: leg.bucket_id.clone(),
            listing_exchange: Some(leg.symbol.exchange.clone()),
            attempts_ls,
            attempts_kis: 0,
            not_before: Some("2026-09-12T00:00:00Z".into()),
            execution_state: "settled".into(),
            coverage_state: coverage_state.into(),
            error_class: "provider_deterministic".into(),
            request_binding: serde_json::json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
        }
    }
    fn isolated_state(leg: &UpdateLeg, coverage: Coverage, attempts_ls: u32) -> UsUpdateState {
        let mut st = state();
        let mut item = fresh(&st, leg);
        item.state.execution_state = Execution::Settled;
        item.state.coverage_state = coverage;
        item.state.ls_attempts = attempts_ls;
        item.state.next_retry_at = Some("2026-09-12T00:00:00Z".into());
        st.isolated.insert(key(leg), item);
        st
    }
    fn supply_leg() -> UpdateLeg {
        let mut value = leg(0);
        value.symbol.symbol = "NFLX".into();
        value.period = "1m".into();
        value.target_date = "2026-08-06".into();
        value.bucket_id = value.target_date.clone();
        value
    }
    fn isolated_supply_state(leg: &UpdateLeg) -> UsUpdateState {
        let mut st = isolated_state(leg, Coverage::MissingTerminal, 2);
        st.isolated.get_mut(&key(leg)).unwrap().state.was_isolated = true;
        st
    }
    async fn seed_supply_day(root: &str, extra_missing: Option<i64>) {
        crate::collection_targets::test_admit(root, &[], &["NFLX"]);
        let date = chrono::NaiveDate::from_ymd_opt(2026, 8, 6).unwrap();
        let start = crate::us_session::local_naive_to_epoch(
            date.pred_opt().unwrap().and_hms_opt(20, 0, 0).unwrap(),
        );
        let end = crate::us_session::local_naive_to_epoch(date.and_hms_opt(20, 0, 0).unwrap());
        assert_eq!(crate::us_session::at(start).trading_date, "2026-08-06");
        assert_eq!(crate::us_session::at(end - 60).trading_date, "2026-08-06");
        assert_eq!(crate::us_session::at(end).trading_date, "2026-08-07");
        let policy =
            crate::provider_minute_cache::supply_windows("LS", "g3203", "NFLX", "1m", "2026-08-06")
                [0];
        let rows: Vec<_> = (start..end)
            .step_by(60)
            .filter(|ts| !(*ts >= policy.start_ts && *ts < policy.end_ts_exclusive))
            .filter(|ts| Some(*ts) != extra_missing)
            .map(|ts| crate::candle::Candle::new(ts, 100., 101., 99., 100., 1.))
            .collect();
        crate::us_candle_store::merge_write(root, "1m", "NFLX", &rows)
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn b26_one_minute_supply_evidence_does_not_classify_direct_n_minute_legs() {
        let root_dir = root("b26-supply-unknown");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        seed_supply_day(&root, None).await;
        let mut leg = supply_leg();
        assert!(supply_retry_plan(&root, &leg, &[]).unwrap().is_some());
        for period in ["3m", "5m"] {
            leg.period = period.into();
            assert!(supply_retry_plan(&root, &leg, &[]).unwrap().is_none());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn w1_supply_settlement_clears_prior_generation_busy_count() {
        let root_dir = root("w1-busy-then-supply");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = supply_leg();
        seed_supply_day(&root, None).await;
        let id = key(&leg);
        let mut st = state();
        let mut executor = Fixture {
            busy_symbol: Some(leg.symbol.symbol.clone()),
            ..Default::default()
        };
        let mut budget = RunBudget::new(20);
        assert_eq!(
            one(&root, &mut st, &leg, &mut executor, &mut budget, &policy())
                .await.unwrap(),
            Disposition::Settled(false)
        );
        assert_eq!(st.isolated[&id].busy_retry_count, 1);
        executor.busy_symbol = None;
        executor.walk_missing = true;
        assert_eq!(
            one(&root, &mut st, &leg, &mut executor, &mut budget, &policy())
                .await.unwrap(),
            Disposition::Settled(false)
        );
        let stored: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        assert_eq!(stored.isolated[&id].state.coverage_state, Coverage::SupplyUnavailable);
        assert_eq!(stored.isolated[&id].busy_retry_count, 0);
        assert_eq!(executor.calls.len(), 2);
    }
    #[tokio::test]
    async fn n15_e_seven_day_retry_skips_only_policy_missing_slots() {
        let root_dir = root("n15-e-policy-only-retry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = supply_leg();
        seed_supply_day(&root, None).await;
        let mut st = isolated_supply_state(&leg);
        let mut executor = Fixture::default();
        let disposition = one(
            &root,
            &mut st,
            &leg,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(disposition, Disposition::Settled(false));
        assert!(executor.calls.is_empty());
        let item = st.isolated.get(&key(&leg)).unwrap();
        assert_eq!(item.state.execution_state, Execution::Settled);
        assert_eq!(item.state.coverage_state, Coverage::MissingTerminal);
        assert_eq!(item.state.ls_attempts, 2);
        assert_eq!(item.supply_windows[0].state, "supply_unavailable");
        assert_eq!(item.supply_windows[0].expected_slots, 119);
        assert_eq!(item.supply_windows[0].missing_slots, 119);
        assert!(item.state.next_retry_at.is_some());
        run(
            &root,
            &mut st,
            &[],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert!(executor.calls.is_empty());
        assert_eq!(st.isolated.get(&key(&leg)).unwrap().state.ls_attempts, 2);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn n15_e_seven_day_retry_keeps_date_leg_for_normal_missing_slot() {
        let root_dir = root("n15-e-normal-slot-retry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = supply_leg();
        let extra_missing = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260806", "170000");
        seed_supply_day(&root, Some(extra_missing)).await;
        let mut st = isolated_supply_state(&leg);
        let mut executor = Fixture::default();
        let disposition = one(
            &root,
            &mut st,
            &leg,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(disposition, Disposition::Settled(false));
        assert_eq!(executor.calls, [("NFLX".into(), Provider::Ls)]);
        let item = st.isolated.get(&key(&leg)).unwrap();
        assert_eq!(item.state.coverage_state, Coverage::SupplyUnavailable);
        assert_eq!(st.unresolved_count, 1);
        assert_eq!(st.failed_cold.len(), 1);
        assert_eq!(item.supply_windows[0].state, "supply_unavailable");
        assert_eq!(item.supply_windows[0].expected_slots, 119);
        assert_eq!(item.supply_windows[0].missing_slots, 119);
        assert_eq!(leg.target_date, "2026-08-06");
        assert_eq!(leg.bucket_id, "2026-08-06");
        let (sdate, edate, _) = super::incremental_minute_bounds(&leg.target_date).unwrap();
        assert_eq!((sdate.as_str(), edate.as_str()), ("20260805", "20260806"));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn n15_e_run_rechecks_durable_supply_recovery_without_current_legs() {
        for walk_missing in [false, true] {
            for new_observation in [false, true] {
                let label = format!(
                    "n15-e-run-supply-recovery-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                );
                let root_dir = root(&label);
                let root = root_dir.as_str().to_owned();
                let _owner = crate::series_ledger_store::test_owner(&root);
                let leg = supply_leg();
                seed_supply_day(&root, None).await;
                let before = supply_retry_plan(&root, &leg, &[]).unwrap().unwrap();
                assert_eq!(
                    before.missing_in_policy, 119,
                    "walk_missing={walk_missing} new_observation={new_observation}"
                );
                let mut st = if walk_missing {
                    state()
                } else {
                    isolated_supply_state(&leg)
                };
                let mut first = Fixture {
                    walk_missing,
                    ..Default::default()
                };
                assert_eq!(
                    one(
                        &root,
                        &mut st,
                        &leg,
                        &mut first,
                        &mut RunBudget::new(20),
                        &policy()
                    )
                    .await
                    .unwrap(),
                    Disposition::Settled(false),
                    "walk_missing={walk_missing} new_observation={new_observation}"
                );
                let item = st.isolated.get(&key(&leg)).unwrap();
                assert_eq!(
                    item.state.coverage_state,
                    if walk_missing {
                        Coverage::SupplyUnavailable
                    } else {
                        Coverage::MissingTerminal
                    }
                );
                assert!(item.state.next_retry_at.is_some());
                assert_eq!(st.unresolved_count, 1);
                let mut restored: UsUpdateState =
                    serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap())
                        .unwrap();
                let mut retry = Fixture::default();
                run(
                    &root,
                    &mut restored,
                    &[],
                    &mut retry,
                    &mut RunBudget::new(20),
                    &policy(),
                )
                .await
                .unwrap();
                assert!(
                    retry.calls.is_empty(),
                    "ordinary seven-day cycle must not send"
                );
                if new_observation {
                    let policy_window = crate::provider_minute_cache::supply_windows(
                        "LS",
                        "g3203",
                        "NFLX",
                        "1m",
                        "2026-08-06",
                    )[0];
                    crate::us_candle_store::merge_write(
                        &root,
                        "1m",
                        "NFLX",
                        &[crate::candle::Candle::new(
                            policy_window.start_ts,
                            100.,
                            101.,
                            99.,
                            100.,
                            1.,
                        )],
                    )
                    .await
                    .unwrap();
                } else {
                    restored
                        .isolated
                        .get_mut(&key(&leg))
                        .unwrap()
                        .supply_windows[0]
                        .policy_revision = "prior-revision".into();
                }
                assert!(
                    supply_retry_plan(
                        &root,
                        &leg,
                        &restored.isolated.get(&key(&leg)).unwrap().supply_windows
                    )
                    .unwrap()
                    .unwrap()
                    .changed_evidence
                );
                run(
                    &root,
                    &mut restored,
                    &[],
                    &mut retry,
                    &mut RunBudget::new(20),
                    &policy(),
                )
                .await
                .unwrap();
                assert_eq!(retry.calls, [("NFLX".into(), Provider::Ls)]);
                if let Some(recovered) = restored.isolated.get(&key(&leg)) {
                    assert_eq!(
                        recovered.state.coverage_state,
                        if recovered.supply_windows.is_empty() {
                            Coverage::CompleteLs
                        } else {
                            Coverage::SupplyUnavailable
                        },
                        "walk_missing={walk_missing} new_observation={new_observation}"
                    );
                } else {
                    assert_eq!(
                        restored.unresolved_count, 0,
                        "walk_missing={walk_missing} new_observation={new_observation}"
                    );
                }
                std::fs::remove_dir_all(root).unwrap();
            }
        }
    }
    #[tokio::test]
    async fn n15_e_removed_policy_window_retries_once_then_resolves_or_keeps_deadline() {
        for fail in [false, true] {
            let root_dir = root("n15-e-removed-policy-window");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            // The current artifact has no AAPL window. Model an older artifact
            // that did by keeping its persisted 119-slot evidence at restart.
            seed_supply_day(&root, None).await;
            let mut old = supply_retry_plan(&root, &supply_leg(), &[])
                .unwrap()
                .unwrap()
                .windows;
            assert_eq!(old[0].missing_slots, 119);
            old[0].id = "retired-aapl-window".into();
            old[0].policy_revision = "retired-policy-revision".into();
            let mut leg = supply_leg();
            leg.symbol.symbol = "AAPL".into();
            crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
            assert!(supply_retry_plan(&root, &leg, &old).unwrap().is_none());
            let mut st = isolated_supply_state(&leg);
            let item = st.isolated.get_mut(&key(&leg)).unwrap();
            item.supply_windows = old;
            item.state.coverage_state = Coverage::SupplyUnavailable;
            item.state.next_retry_at = Some("2099-09-12T00:00:00Z".into());
            persist(&root, &mut st, &RunBudget::new(20)).unwrap();
            let mut restored: UsUpdateState =
                serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
            let mut executor = Fixture {
                fail_symbol: fail.then(|| "AAPL".into()),
                ..Default::default()
            };
            run(
                &root,
                &mut restored,
                &[],
                &mut executor,
                &mut RunBudget::new(20),
                &policy(),
            )
            .await
            .unwrap();
            assert!(
                !executor.calls.is_empty(),
                "policy removal reopens before seven days"
            );
            let item = restored.isolated.get(&key(&leg)).unwrap();
            assert!(item.supply_windows.is_empty());
            if fail {
                assert_eq!(item.state.coverage_state, Coverage::MissingTerminal);
                assert!(item.state.next_retry_at.as_deref().is_some_and(|at| {
                    chrono::DateTime::parse_from_rfc3339(at)
                        .unwrap()
                        .timestamp()
                        > Utc::now().timestamp() + 6 * 86400
                }));
            } else {
                assert_eq!(item.state.coverage_state, Coverage::CompleteLs);
                assert_eq!(restored.unresolved_count, 0);
                let sends = executor.calls.len();
                run(
                    &root,
                    &mut restored,
                    &[],
                    &mut executor,
                    &mut RunBudget::new(20),
                    &policy(),
                )
                .await
                .unwrap();
                assert_eq!(
                    executor.calls.len(),
                    sends,
                    "completed coordinate must not resend"
                );
            }
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[tokio::test]
    async fn n15_e_policy_revision_or_observation_reopens_settled_retry() {
        for new_observation in [false, true] {
            let root_dir = root("n15-e-revision-or-observation");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let leg = supply_leg();
            seed_supply_day(&root, None).await;
            let mut st = isolated_supply_state(&leg);
            let mut executor = Fixture::default();
            let _ = one(
                &root,
                &mut st,
                &leg,
                &mut executor,
                &mut RunBudget::new(20),
                &policy(),
            )
            .await
            .unwrap();
            if new_observation {
                crate::us_candle_store::merge_write(
                    &root,
                    "1m",
                    "NFLX",
                    &[crate::candle::Candle::new(
                        1786053600, 100., 101., 99., 100., 1.,
                    )],
                )
                .await
                .unwrap();
            } else {
                st.isolated.get_mut(&key(&leg)).unwrap().supply_windows[0].policy_revision =
                    "previous-revision".into();
            }
            let disposition = one(
                &root,
                &mut st,
                &leg,
                &mut executor,
                &mut RunBudget::new(20),
                &policy(),
            )
            .await
            .unwrap();
            assert_eq!(disposition, Disposition::Settled(new_observation));
            assert_eq!(executor.calls, [("NFLX".into(), Provider::Ls)]);
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    pub(super) fn policy() -> Policy {
        Policy {
            deadline: None,
            delays: [StdDuration::ZERO; 2],
        }
    }
    #[derive(Default)]
    struct Fixture {
        pause_after_send: Option<String>,
        calls: Vec<(String, Provider)>,
        called_buckets: Vec<String>,
        bad_odd: bool,
        fail_symbol: Option<String>,
        busy_symbol: Option<String>,
        busy_all: bool,
        weekend_root: Option<String>,
        weekend_now: Option<i64>,
        expect_resumed_queue: Option<String>,
        windowed_sends: Vec<String>,
        global: bool,
        empty: bool,
        response_error: Option<&'static str>,
        walk_missing: bool,
        gap_root: Option<String>,
        physical_caps: Vec<(Provider, Option<u8>)>,
    }
    impl Executor for Fixture {
        fn execute<'a>(
            &'a mut self,
            leg: &'a UpdateLeg,
            provider: Provider,
            budget: &'a mut RunBudget,
            max_physical_attempts: Option<u8>,
        ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
            self.calls.push((leg.symbol.symbol.clone(), provider));
            self.called_buckets.push(leg.bucket_id.clone());
            self.physical_caps.push((provider, max_physical_attempts));
            budget.spend_calls(1);
            if let Some(root) = self.pause_after_send.take() {
                crate::candle_store::collection_gate::control(&root, "drain").unwrap();
            }
            if let Some(root) = self.expect_resumed_queue.as_deref() {
                let queue = crate::weekend_period_queue::WeekendPeriodQueue::open(root).unwrap();
                let item = queue
                    .snapshot()
                    .into_iter()
                    .find(|item| item.key.symbol == leg.symbol.symbol)
                    .expect("retry queue coordinate");
                assert_eq!(
                    item.state,
                    crate::weekend_period_queue::PeriodQueueState::Queued,
                    "isolated carry coordinate must reopen before provider execution"
                );
            }
            let admission = match self.weekend_root.as_deref() {
                Some(root) => crate::weekend_period_queue::admit_confirmed_period_at(
                    root,
                    "us",
                    &leg.symbol.exchange,
                    &leg.symbol.symbol,
                    &leg.period,
                    &leg.bucket_id,
                    &leg.target_date,
                    None,
                    "America/New_York:test",
                    "fixture",
                    "",
                    "test",
                    crate::weekend_period_queue::WeekendTransportCapability {
                        signed_start_end_window: true,
                    },
                    self.weekend_now.unwrap_or_else(weekend_inside),
                )
                .map(|_| ()),
                None => Ok(()),
            };
            if self.weekend_root.is_some() && admission.is_ok() {
                self.windowed_sends.push(leg.symbol.symbol.clone());
            }
            let bad = self.bad_odd && leg.symbol.symbol[1..].parse::<usize>().unwrap() % 2 == 1
                || self.fail_symbol.as_deref() == Some(leg.symbol.symbol.as_str());
            let busy =
                self.busy_all || self.busy_symbol.as_deref() == Some(leg.symbol.symbol.as_str());
            let global = self.global;
            let empty = self.empty;
            let response_error = self.response_error;
            let walk_missing = self.walk_missing;
            let gap_root = self.gap_root.clone();
            Box::pin(async move {
                admission?;
                if busy {
                    return Err(
                        anyhow::Error::new(crate::series_ledger_store::StoreError::new(
                            crate::series_ledger_store::ErrorKind::GenerationBusy,
                            "market calendar changed during replay",
                        ))
                        .context("calendar projection for coordinate"),
                    );
                }
                if global {
                    anyhow::bail!("LS credentials absent");
                }
                if let Some(message) = response_error {
                    anyhow::bail!("{message}");
                }
                if bad {
                    anyhow::bail!("nonpositive price fixture");
                }
                let provider_gaps = gap_root.as_deref().map(|root| {
                    update_provider_gaps(root, &leg.symbol.symbol, &leg.period,
                        &leg.target_date, leg.daily_back_days, leg.completion.as_ref())
                }).transpose()?.unwrap_or_default();
                if empty {
                    return Ok(UpdatePeriodOutcome { provider_gaps, ..Default::default() });
                }
                if walk_missing {
                    anyhow::bail!("target minute walk missing or incomplete");
                }
                Ok(UpdatePeriodOutcome {
                    stored_rows: 1,
                    proof_ids: if let Some(root) = gap_root.as_deref() {
                        committed_target_proofs(root, &leg.period, &leg.symbol.symbol, &leg.target_date)?
                    } else { vec!["fixture-committed-target".into()] },
                    provider_gaps,
                    ..Default::default()
                })
            })
        }
    }
    fn fix1_old_gap(root: &str, symbol: &str) {
        crate::provider_bad_rows::tests::initialize(root);
        let raw = serde_json::json!({"rsp_cd":"00000","g3204OutBlock1":[{
            "date":"20030102","open":"broken","high":"110","low":"90","close":"105","volume":"1"
        }]}).to_string();
        let mut proof = crate::candle_ingestion::ProviderProof {
            provider:"ls".into(), endpoint_tr:"g3204".into(),
            response_hash:crate::candle_csv::sha(raw.as_bytes()), raw_response:raw,
            response_at:Utc::now().to_rfc3339(), http_status:200, ..Default::default()
        };
        crate::provider_bad_rows::ingestion::classify(root, "fix1-old-gap",
            &crate::provider_bad_rows::ingestion::Coordinate {
                market:"us", venue:"us", session:"regular", symbol, period:"D"
            }, &mut proof, None, |ts| Ok(Some(ts)), Utc::now(), false).unwrap();
        assert_eq!(crate::provider_bad_rows::ingestion::gaps(root,"us","us",symbol,"D",None).unwrap().unhandled, 1);
    }

    #[tokio::test]
    async fn unit2_fix1_old_gap_does_not_block_new_committed_target() {
        let root_dir = root("fix1-gap-normal");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = leg(0);
        crate::collection_targets::test_admit(&root, &[], &[&leg.symbol.symbol]);
        fix1_old_gap(&root, &leg.symbol.symbol);
        crate::candle_provenance::scope(async {
            let raw = serde_json::json!({"rsp_cd":"00000","g3204OutBlock1":[{
                "date":"20260904","open":"100","high":"110","low":"90","close":"105","volume":"1"
            }]}).to_string();
            crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                provider:"ls".into(), endpoint_tr:"g3204".into(),
                response_hash:crate::candle_csv::sha(raw.as_bytes()), raw_response:raw,
                response_at:Utc::now().to_rfc3339(), http_status:200, ..Default::default()
            });
            let ts = NaiveDate::parse_from_str(&leg.target_date,"%Y-%m-%d").unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            merge_write(&root, "D", &leg.symbol.symbol, &[Candle::new(ts,100.,110.,90.,105.,1.)]).await.unwrap();
        }).await;
        let mut st = state();
        let mut previous = fresh(&st, &leg);
        previous.state.was_isolated = true;
        st.isolated.insert(key(&leg), previous);
        let mut executor = Fixture { gap_root:Some(root.clone()), ..Default::default() };
        assert_eq!(one(&root, &mut st, &leg, &mut executor, &mut RunBudget::new(20), &policy()).await.unwrap(), Disposition::Settled(true));
        let item = &st.isolated[&key(&leg)];
        assert_eq!(item.state.coverage_state, Coverage::CompleteLs);
        assert!(item.state.resolved_at.is_some());
        assert!(item.state.provider_bad_rows.is_empty());
        assert_eq!(crate::provider_bad_rows::ingestion::gaps(&root,"us","us",&leg.symbol.symbol,"D",None).unwrap().unhandled,1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn unit2_fix1_old_gap_cannot_settle_missing_target_as_gap() {
        let root_dir = root("fix1-gap-no-target");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = leg(0);
        crate::collection_targets::test_admit(&root, &[], &[&leg.symbol.symbol]);
        fix1_old_gap(&root, &leg.symbol.symbol);
        assert!(committed_target_proofs(&root, "D", &leg.symbol.symbol, &leg.target_date).is_err(),
            "an unrelated gap cannot exempt the exact-target proof requirement");
        let mut st = state();
        let mut executor = Fixture { empty:true, gap_root:Some(root.clone()), ..Default::default() };
        assert_eq!(one(&root, &mut st, &leg, &mut executor, &mut RunBudget::new(20), &policy()).await.unwrap(), Disposition::Settled(false));
        let item = &st.isolated[&key(&leg)];
        assert!(!matches!(item.state.coverage_state, Coverage::ProviderGapUnhandled | Coverage::ProviderGapExcluded));
        assert_eq!(item.state.last_error_class, "provider_empty");
        assert!(item.state.last_error.contains("ls_no_data_without_proof"));
        assert!(item.state.resolved_at.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_daily_rotation_gives_current_and_carried_minutes_a_send_under_saturation() {
        let root_dir = root("b26-carry-fair");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C01", "C02"]);
        let minute = |symbol, date: &str| {
            let mut item = leg(symbol);
            item.period = "5m".into();
            item.target_date = date.into();
            item.bucket_id = date.into();
            item
        };
        let mut checkpoint = state();
        let old = minute(0, "2026-09-03");
        // Carry means real history; never-visited legs are re-planned, not carried (BT #28).
        let mut carried = fresh(&checkpoint, &old);
        carried.state.was_isolated = true;
        checkpoint.isolated.insert(key(&old), carried);
        let mut executor = Fixture::default();
        for (day, first) in [("2026-09-04", "C01"), ("2026-09-05", "C00")] {
            checkpoint.target_date = day.into();
            checkpoint.next_leg = 0;
            checkpoint.done = 0;
            checkpoint.campaign_id = format!("fixture-{day}");
            let today = [minute(1, day), minute(2, day)];
            run(&root, &mut checkpoint, &today, &mut executor, &mut RunBudget::new(1), &policy())
                .await.unwrap();
            assert_eq!(executor.calls.last().unwrap().0, first);
            checkpoint = checked_update_state(&root, false).unwrap();
        }
        assert_eq!(executor.called_buckets, ["2026-09-04", "2026-09-03"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[derive(Clone)]
    struct ParallelFixture {
        calls: Arc<Mutex<Vec<String>>>,
        delay_ms: u64,
    }
    impl Executor for ParallelFixture {
        fn fork(&self) -> Option<Self> {
            Some(self.clone())
        }
        fn healthy_keys(&self, _period: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
            Box::pin(async { 4 })
        }
        fn execute<'a>(
            &'a mut self,
            leg: &'a UpdateLeg,
            _provider: Provider,
            budget: &'a mut RunBudget,
            _max_physical_attempts: Option<u8>,
        ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
            self.calls.lock().unwrap().push(leg.symbol.symbol.clone());
            budget.spend_calls(1);
            let delay = self.delay_ms;
            Box::pin(async move {
                if delay > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
                Ok(UpdatePeriodOutcome {
                    stored_rows: 1,
                    proof_ids: vec!["fixture-committed-target".into()],
                    ..Default::default()
                })
            })
        }
    }

    /// `ParallelFixture` whose first `blind` health polls report no healthy key.
    #[derive(Clone)]
    struct BlindThenHealthy {
        inner: ParallelFixture,
        polls: Arc<std::sync::atomic::AtomicUsize>,
        blind: usize,
    }
    impl Executor for BlindThenHealthy {
        fn fork(&self) -> Option<Self> {
            Some(self.clone())
        }
        fn healthy_keys(&self, _period: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
            let seen = self.polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let healthy = if seen < self.blind { 0 } else { 4 };
            Box::pin(async move { healthy })
        }
        fn execute<'a>(
            &'a mut self,
            leg: &'a UpdateLeg,
            provider: Provider,
            budget: &'a mut RunBudget,
            max_physical_attempts: Option<u8>,
        ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
            self.inner.execute(leg, provider, budget, max_physical_attempts)
        }
    }

    fn carry_minute(i: usize) -> UpdateLeg {
        let mut item = leg(i);
        item.period = "1m".into();
        item.tier = UpdateTier::Hot;
        item.target_date = "2026-09-03".into();
        item.bucket_id = item.target_date.clone();
        item
    }

    /// BT #71 item 2: a carried leg whose coordinate is held elsewhere is requeued
    /// (not lost) and does not stop later legs from using the free worker slots.
    #[tokio::test]
    async fn bt71_locked_carry_leg_is_requeued_and_does_not_starve_others() {
        let root_dir = root("bt71-locked-carry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C02", "C03"]);
        let mut st = state();
        for symbol in [2, 3] {
            let carry = carry_minute(symbol);
            let mut item = fresh(&st, &carry);
            item.state.was_isolated = true;
            st.isolated.insert(key(&carry), item);
        }
        let current = carry_minute(0);
        let held = collection_gate::coordinate(&root, &carry_minute(2));
        let guard = held.lock_owned().await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut executor = ParallelFixture { calls: calls.clone(), delay_ms: 0 };
        let release = async {
            tokio::time::sleep(StdDuration::from_millis(1500)).await;
            drop(guard);
        };
        let legs = [current];
        let mut budget = RunBudget::new(0);
        let run_policy = policy();
        let (result, ()) = tokio::join!(
            run(&root, &mut st, &legs, &mut executor, &mut budget, &run_policy),
            release
        );
        result.unwrap();
        let seen = calls.lock().unwrap().clone();
        assert!(seen.iter().any(|s| s == "C02"), "locked carry leg must not be lost: {seen:?}");
        let position = |name: &str| seen.iter().position(|s| s == name).unwrap_or(usize::MAX);
        assert!(position("C03") < position("C02"), "others must not starve behind the locked leg: {seen:?}");
        assert!(position("C00") < position("C02"), "{seen:?}");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// BT #71 item 2: a carried leg popped just before admission refuses (no healthy
    /// key) is requeued and runs once admission recovers.
    #[tokio::test]
    async fn bt71_carry_leg_survives_admission_refusal() {
        let root_dir = root("bt71-admission-carry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C02"]);
        let mut st = state();
        let carry = carry_minute(2);
        let mut item = fresh(&st, &carry);
        item.state.was_isolated = true;
        st.isolated.insert(key(&carry), item);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut executor = BlindThenHealthy {
            inner: ParallelFixture { calls: calls.clone(), delay_ms: 0 },
            polls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            blind: 1,
        };
        run(&root, &mut st, &[], &mut executor, &mut RunBudget::new(0), &policy())
            .await
            .unwrap();
        assert_eq!(*calls.lock().unwrap(), vec!["C02".to_string()]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Every key down and any provider call counted: a committed intent must settle offline.
    #[derive(Clone)]
    struct NoBrokerExecutor {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl Executor for NoBrokerExecutor {
        fn fork(&self) -> Option<Self> {
            Some(self.clone())
        }
        fn healthy_keys(&self, _period: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
            Box::pin(async { 0 })
        }
        fn execute<'a>(
            &'a mut self,
            _leg: &'a UpdateLeg,
            _provider: Provider,
            _budget: &'a mut RunBudget,
            _max_physical_attempts: Option<u8>,
        ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Err(anyhow!("broker must not be called")) })
        }
    }

    /// BT #71 item 1: WAL commit on the `by-id` file, crash before the checkpoint.
    #[tokio::test]
    async fn bt71_by_id_wal_committed_crash_recovery_settles_without_refetch() {
        use crate::candle_ingestion::{EndProof, ProviderProof};
        let root_dir = crate::test_temp::TestTempDir::new("bt71-by-id-wal");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let record = crate::us_ticker_identity::coords::register_or_observe_symbol(
            &root, "C00", "NAS", None, None, None, Utc::now(),
        )
        .unwrap();
        let key_text = record.security_key().as_str().to_owned();
        let mut leg = leg(0);
        leg.security_key = Some(key_text.clone());
        leg.symbol.security_key = Some(key_text.clone());
        let by_id = crate::us_ticker_identity::coords::by_id_csv_path(&root, "D", record.security_key()).unwrap();
        let legacy = csv_path(&root, "D", "C00");
        let intent = "bt71-intent";
        let raw = r#"{"rsp_cd":"00000","g3204OutBlock1":[]}"#;
        let day = NaiveDate::parse_from_str(&leg.target_date, "%Y-%m-%d").unwrap();
        let bar = Candle::new(day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(), 10.0, 11.0, 9.0, 10.5, 100.0);
        let proof = ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "20260904".into(),
            request_date_end: "20260904".into(),
            request_hash: crate::candle_csv::sha(b"fixture GET query"),
            raw_response: raw.into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            response_at: "2026-09-10T00:00:00Z".into(),
            end_proof: Some(EndProof::TrContN),
            http_status: 200,
            provider_code: "00000".into(),
            ..Default::default()
        };
        // Production writer path: `writer_coordinate` -> `candle_wal::merge_runtime`.
        crate::candle_wal::collection_scope(
            intent.into(),
            crate::candle_provenance::scope(async {
                crate::candle_provenance::capture(proof);
                merge_write_for_symbol(&root, "D", &leg.symbol, &[bar]).await
            }),
        )
        .await
        .unwrap();
        assert!(by_id.exists() && !legacy.exists());
        assert!(crate::candle_wal::collection_committed(&root, &by_id, intent).unwrap());

        let mut st = state();
        let mut item = fresh(&st, &leg);
        item.state.was_isolated = true;
        item.state.execution_state = Execution::LsInflight;
        item.state.commit_intent = Some(intent.into());
        st.isolated.insert(key(&leg), item);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut executor = NoBrokerExecutor { calls: calls.clone() };
        let legs = [leg.clone()];
        let mut budget = RunBudget::new(0);
        let run_policy = policy();
        tokio::time::timeout(
            StdDuration::from_secs(5),
            run(&root, &mut st, &legs, &mut executor, &mut budget, &run_policy),
        )
        .await
        .expect("committed ByIdV1 WAL must recover immediately even with 0 healthy keys")
        .unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0, "no broker call");
        assert_eq!(st.done, 1);
        assert_eq!(st.isolated[&key(&leg)].state.coverage_state, Coverage::CompleteLs);
        assert!(!legacy.exists(), "legacy ticker file must stay absent");
    }

    /// BT #126: the same crash-recovery settle reads the committed CSV off the runtime thread.
    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_us_update_reads_csv_off_tokio_runtime_thread() {
        use crate::candle_ingestion::{EndProof, ProviderProof};
        let runtime_tid = std::thread::current().id();
        let root_dir = crate::test_temp::TestTempDir::new("bt126-f2-us-update");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let record = crate::us_ticker_identity::coords::register_or_observe_symbol(
            &root, "C00", "NAS", None, None, None, Utc::now(),
        )
        .unwrap();
        let key_text = record.security_key().as_str().to_owned();
        let mut leg = leg(0);
        leg.security_key = Some(key_text.clone());
        leg.symbol.security_key = Some(key_text.clone());
        let by_id = crate::us_ticker_identity::coords::by_id_csv_path(&root, "D", record.security_key()).unwrap();
        let legacy = csv_path(&root, "D", "C00");
        let intent = "bt126-intent";
        let raw = r#"{"rsp_cd":"00000","g3204OutBlock1":[]}"#;
        let day = NaiveDate::parse_from_str(&leg.target_date, "%Y-%m-%d").unwrap();
        let bar = Candle::new(day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(), 10.0, 11.0, 9.0, 10.5, 100.0);
        let proof = ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "20260904".into(),
            request_date_end: "20260904".into(),
            request_hash: crate::candle_csv::sha(b"fixture GET query"),
            raw_response: raw.into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            response_at: "2026-09-10T00:00:00Z".into(),
            end_proof: Some(EndProof::TrContN),
            http_status: 200,
            provider_code: "00000".into(),
            ..Default::default()
        };
        // Production writer path: `writer_coordinate` -> `candle_wal::merge_runtime`.
        crate::candle_wal::collection_scope(
            intent.into(),
            crate::candle_provenance::scope(async {
                crate::candle_provenance::capture(proof);
                merge_write_for_symbol(&root, "D", &leg.symbol, &[bar]).await
            }),
        )
        .await
        .unwrap();
        assert!(by_id.exists() && !legacy.exists());
        assert!(crate::candle_wal::collection_committed(&root, &by_id, intent).unwrap());

        let mut st = state();
        let mut item = fresh(&st, &leg);
        item.state.was_isolated = true;
        item.state.execution_state = Execution::LsInflight;
        item.state.commit_intent = Some(intent.into());
        st.isolated.insert(key(&leg), item);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut executor = NoBrokerExecutor { calls: calls.clone() };
        let legs = [leg.clone()];
        let mut budget = RunBudget::new(0);
        let run_policy = policy();
        tokio::time::timeout(
            StdDuration::from_secs(5),
            run(&root, &mut st, &legs, &mut executor, &mut budget, &run_policy),
        )
        .await
        .expect("committed ByIdV1 WAL must recover immediately even with 0 healthy keys")
        .unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0, "no broker call");
        assert_eq!(st.done, 1);
        assert_eq!(st.isolated[&key(&leg)].state.coverage_state, Coverage::CompleteLs);
        let seen = crate::candle_csv::test_async_read_threads(&by_id);
        assert!(!seen.is_empty(), "NoTradeProved check must read via read_async");
        assert!(seen.iter().all(|t| *t != runtime_tid), "{seen:?}");
        assert!(!legacy.exists(), "legacy ticker file must stay absent");
    }

    /// BT #71 item 4: resolved `was_isolated` items of earlier campaigns are dropped
    /// at rollover; unfinished and current-campaign diagnostics stay.
    #[test]
    fn bt71_campaign_rollover_bounds_resolved_isolated_items() {
        let mut st = state();
        let mut longest = 0;
        for round in 0..10 {
            st.campaign_id = format!("campaign-{round}");
            let resolved = leg(round);
            let mut item = fresh(&st, &resolved);
            item.state.was_isolated = true;
            item.state.coverage_state = Coverage::CompleteLs;
            st.isolated.insert(key(&resolved), item);
            let open = leg(100 + round);
            let mut item = fresh(&st, &open);
            item.state.was_isolated = true;
            item.state.coverage_state = Coverage::MissingRetryable;
            st.isolated.insert(key(&open), item);
            parallel_update::prune_resolved_prior_campaign_isolated(&mut st);
            // current campaign's own resolved diagnostic is kept
            assert!(st.isolated.contains_key(&key(&resolved)));
            longest = longest.max(st.isolated.len());
            // next rollover: this campaign's resolved item becomes "prior"
        }
        st.campaign_id = "campaign-final".into();
        parallel_update::prune_resolved_prior_campaign_isolated(&mut st);
        assert_eq!(st.isolated.len(), 10, "only the 10 unfinished items remain");
        assert_eq!(st.unresolved_count, 10);
        assert!(longest <= 20 + 1);
    }

    #[tokio::test]
    async fn b26_unlimited_parallel_run_sends_current_before_carry_and_resumes_after_cursor() {
        let root_dir = root("b26-unlimited-parallel-carry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let codes = ["C00", "C01", "C02", "C03", "C04", "C05", "C06", "C07", "C08", "C09"];
        crate::collection_targets::test_admit(&root, &[], &codes);
        let minute = |symbol: usize, date: &str| {
            let mut item = leg(symbol);
            item.period = "1m".into();
            item.tier = UpdateTier::Hot;
            item.target_date = date.into();
            item.bucket_id = date.into();
            item
        };
        let mut st = state();
        for symbol in 2..10 {
            let carry = minute(symbol, "2026-09-03");
            // Carry means real history; never-visited legs are re-planned (BT #28).
            let mut item = fresh(&st, &carry);
            item.state.was_isolated = true;
            st.isolated.insert(key(&carry), item);
        }
        let current = vec![minute(0, "2026-09-04"), minute(1, "2026-09-04")];
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut first = ParallelFixture { calls: calls.clone(), delay_ms: 3_000 };
        // Production default: no call guard, so `limited == false`. A short
        // wall window ends the run after the first parallel wave without any
        // paused/error path; the serial fixture never advances current work here.
        let first_policy = Policy {
            deadline: Some(Instant::now() + StdDuration::from_secs(2)),
            delays: [StdDuration::ZERO; 2],
        };
        run(&root, &mut st, &current, &mut first, &mut RunBudget::new(0), &first_policy)
            .await
            .unwrap();
        let run_one: Vec<String> = calls.lock().unwrap().clone();
        assert!(run_one.iter().any(|symbol| symbol == "C00"));
        assert!(run_one.iter().any(|symbol| symbol == "C01"),
            "current minute work must be sent in the same unlimited parallel run: {run_one:?}");
        let carry: Vec<String> = run_one.iter().filter(|s| s.starts_with("C0") && *s != "C00" && *s != "C01").cloned().collect();
        assert!(!carry.is_empty(), "carry backlog shares the parallel lanes: {run_one:?}");
        assert!(carry.len() < 8, "the window keeps some carry for the next run: {run_one:?}");
        let cursor = current_update_state(&root).minute_rotation_cursor.clone();
        assert!(!cursor.is_empty(), "rotation cursor is persisted after the run");

        calls.lock().unwrap().clear();
        let mut second = ParallelFixture { calls: calls.clone(), delay_ms: 0 };
        run(&root, &mut st, &current, &mut second, &mut RunBudget::new(0), &policy())
            .await
            .unwrap();
        let run_two: Vec<String> = calls.lock().unwrap().clone();
        let mut all = run_one;
        all.extend(run_two.clone());
        for symbol in &codes[2..] {
            assert!(all.iter().any(|seen| seen == symbol),
                "persisted cursor must carry the backlog across runs: missing {symbol} in {all:?}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_minute_budget_rotates_current_and_carry_without_starvation() {
        let root_dir = root("b26-minute-fair-rotation");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C01", "C02", "C03"]);
        let minute = |symbol: usize, date: &str| {
            let mut item = leg(symbol);
            item.period = "1m".into();
            item.target_date = date.into();
            item.bucket_id = date.into();
            item
        };
        let mut st = state();
        for symbol in [2, 3] {
            let carry = minute(symbol, "2026-09-03");
            let mut item = fresh(&st, &carry);
            item.state.execution_state = Execution::Settled;
            item.state.coverage_state = Coverage::MissingRetryable;
            item.state.was_isolated = true;
            item.state.last_error_class = "generation_busy".into();
            item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
            st.isolated.insert(key(&carry), item);
        }
        let current = vec![minute(0, "2026-09-04"), minute(1, "2026-09-04")];
        let mut executor = Fixture::default();
        let mut sent = std::collections::BTreeSet::new();
        let mut first_run = Vec::new();
        for run_index in 0..4 {
            let before = executor.calls.len();
            run(&root, &mut st, &current, &mut executor, &mut RunBudget::new(2), &policy())
                .await
                .unwrap();
            let calls: Vec<String> = executor.calls[before..]
                .iter().map(|(symbol, _)| symbol.clone()).collect();
            if run_index == 0 {
                first_run = calls.clone();
            }
            sent.extend(calls);
            if sent.len() == 4 {
                break;
            }
        }
        assert!(
            first_run.iter().any(|symbol| symbol == "C02" || symbol == "C03"),
            "carry backlog must share the multi-slot minute budget: {first_run:?}"
        );
        assert!(
            first_run.iter().any(|symbol| symbol == "C00" || symbol == "C01"),
            "current minute work must advance in the same run: {first_run:?}"
        );
        assert_eq!(
            sent,
            ["C00", "C01", "C02", "C03"].into_iter().map(String::from).collect(),
            "the rotation must reach every current and carried coordinate"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    fn state() -> UsUpdateState {
        UsUpdateState {
            campaign_id: "fixture-campaign".into(),
            target_date: "2026-09-04".into(),
            ..Default::default()
        }
    }

    /// C3(PLAN-v0.3 §3.3) 레그 직전 판정: 수집 대상에서 빠진 종목의 동결 레그는 공급자를
    /// 부르지 않고 `target_removed` 로 정산된다(재개 검증이 요구하는 근거 포함). 다시
    /// 추가하면 같은 레그가 공급자를 부른다.
    #[tokio::test]
    async fn c4_f1_drain_at_leg_boundary_allows_maintenance_and_resume() {
        use crate::candle_store::collection_gate as gate;
        let root_dir = root("c4-f1-drain");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C01"]);
        let legs = vec![leg(0), leg(1)];
        let mut st = state();
        let mut executor = Fixture { pause_after_send: Some(root.clone()), ..Default::default() };
        let mut budget = RunBudget::new(20);
        run(&root, &mut st, &legs, &mut executor, &mut budget, &policy()).await.unwrap();
        assert_eq!(executor.calls.len(), 1, "no second leg/attempt after stop");
        assert_eq!(st.next_leg, 1);
        assert!(st.resume_pending);
        assert_eq!(budget.used, 1);
        assert_eq!(gate::control(&root,"status").unwrap()["drained"], true);
        let maintenance = gate::maintenance(&root).unwrap();
        maintenance.sync_scope(|| assert!(gate::writer(&root).is_ok()));
        assert!(gate::control(&root,"resume").is_err());
        drop(maintenance);
        assert_eq!(gate::control(&root,"resume").unwrap()["paused"], false);
        let mut executor = Fixture::default();
        run(&root, &mut st, &legs, &mut executor, &mut RunBudget::new(20), &policy()).await.unwrap();
        assert_eq!(executor.calls.len(), 1, "resume only the remaining leg");
        assert_eq!(st.next_leg, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn c3_removed_target_leg_settles_without_provider_call() {
        let root_dir = root("c3-leg-removed");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let us = crate::collection_targets::Market::Us;
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        crate::collection_targets::set_mode(&root, us, crate::collection_targets::Mode::List, |_| Ok(()))
            .unwrap();
        let leg = leg(0);
        let mut st = state();
        let mut executor = Fixture::default();
        let disposition = one(&root, &mut st, &leg, &mut executor, &mut RunBudget::new(20), &policy())
            .await
            .unwrap();
        assert_eq!(disposition, Disposition::Settled(true));
        assert!(executor.calls.is_empty(), "빠진 종목은 부르지 않는다");
        let item = st.isolated.get(&key(&leg)).unwrap();
        assert_eq!(item.state.coverage_state, Coverage::TargetRemoved);
        assert!(has_completion_proof(item), "재개 검증이 정산 근거를 요구한다");

        crate::collection_targets::add_symbols(&root, us, &["C00".into()]).unwrap();
        let mut st = state();
        let mut executor = Fixture::default();
        one(&root, &mut st, &leg, &mut executor, &mut RunBudget::new(20), &policy())
            .await
            .unwrap();
        assert!(!executor.calls.is_empty(), "다시 추가하면 받는다");
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn c4_f2_inner_campaign_rejection_restores_daily_pending() {
        let _update_gate = crate::test_update_gate::us().await;
        let root_dir = root("c4-f2-inner-admission");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        let before = serde_json::to_value(&st).unwrap();
        let mut executor = Fixture::default();
        let mut budget = RunBudget::new(20);
        // The outer admission has succeeded; drain can arrive before run_inner.
        let outer = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        crate::candle_store::collection_gate::control(&root, "drain").unwrap();
        assert!(run(&root, &mut st, &[leg(0)], &mut executor, &mut budget, &policy()).await.is_err());
        assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
        assert_eq!(before, serde_json::to_value(&st).unwrap());
        assert!(executor.calls.is_empty());
        assert_eq!(budget.used, 0);
        assert!(!update_state_path(&root).exists());
        drop(outer);
        crate::candle_store::collection_gate::control(&root, "resume").unwrap();
        // The pending scheduler can admit the unchanged work on its next tick.
        let retry = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        drop(retry);
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn m2_storage_admission_preserves_state_and_sends_no_provider_retry() {
        let root_dir = root("m2-storage-pending");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        owner.block_startup_writes("synthetic startup EIO: original cause".into());
        let mut st = state();
        let before = serde_json::to_value(&st).unwrap();
        let mut executor = Fixture::default();
        let error = run(
            &root,
            &mut st,
            &[leg(0)],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap_err();
        let source = error
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .unwrap();
        assert_eq!(
            source.kind,
            crate::series_ledger_store::ErrorKind::StorageUnavailable
        );
        assert!(source
            .detail
            .contains("synthetic startup EIO: original cause"));
        assert_eq!(before, serde_json::to_value(&st).unwrap());
        assert!(executor.calls.is_empty());
        assert!(!update_state_path(&root).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b37_ls_daily_and_period_failures_keep_their_original_reason() {
        for (period, class, message) in [
            ("D", "provider_response_invalid", "ls g3204 response missing expected g3204OutBlock1"),
            ("W", "provider_empty", "ls_no_data_without_proof: LS empty response"),
        ] {
            let root_dir = root("b37-ls-terminal");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let leg = weekend_leg(0, period);
            let mut st = state();
            let mut executor = Fixture {
                response_error: Some(message),
                ..Default::default()
            };
            let mut budget = RunBudget::new(8);
            assert_eq!(
                one(&root, &mut st, &leg, &mut executor, &mut budget, &policy()).await.unwrap(),
                Disposition::Settled(false)
            );
            let persisted = current_update_state(&root);
            let saved = &persisted.isolated[&key(&leg)].state;
            assert_eq!(saved.execution_state, Execution::Settled);
            assert_eq!(saved.coverage_state, Coverage::MissingTerminal);
            assert_eq!(saved.source, "ls");
            assert_eq!(saved.last_error_class, class);
            assert_eq!(saved.last_error, message);
            let expected = classify_attempt_error(Provider::Ls, anyhow!("{message}"));
            assert_eq!(saved.proof_ids, [expected.proof_ids.as_slice(); 2].concat());
            assert_eq!(executor.calls, vec![(leg.symbol.symbol.clone(), Provider::Ls); 2]);
            assert_eq!((saved.ls_attempts, saved.kis_attempts, budget.used), (2, 0, 2));
            assert!(saved.next_retry_at.as_deref().is_some_and(|at| {
                chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp()
                    > Utc::now().timestamp() + 6 * 86400
            }));
        }
    }

    #[tokio::test]
    async fn us_update_speed_deterministic_rejection_isolates_without_backoff() {
        let root_dir = root("speed-deterministic");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = leg(0);
        let mut st = state();
        let mut executor = Fixture {
            fail_symbol: Some(leg.symbol.symbol.clone()),
            ..Default::default()
        };
        let mut budget = RunBudget::new(8);
        let result = tokio::time::timeout(
            StdDuration::from_secs(2),
            one(
                &root,
                &mut st,
                &leg,
                &mut executor,
                &mut budget,
                &Policy::production(600),
            ),
        )
        .await
        .expect("deterministic rejection must not sleep for 60 seconds")
        .unwrap();
        assert_eq!(result, Disposition::Settled(false));
        assert_eq!(executor.calls.len(), 1);
        let item = &st.isolated[&key(&leg)];
        assert_eq!(item.state.ls_attempts, 1);
        assert_eq!(item.state.kis_attempts, 0);
        assert_eq!(item.state.last_error_class, "nonpositive_price");
        assert_eq!(item.state.coverage_state, Coverage::MissingTerminal);
        assert!(item.state.was_isolated && !item.state.proof_ids.is_empty());
        assert!(
            item.state.next_retry_at.is_some(),
            "preserve later isolation recovery"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn eleven_isolated_failures_do_not_pin_later_successes_or_claim_coverage() {
        let root_dir = root("eleven");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let legs: Vec<_> = (0..23).map(leg).collect();
        let mut st = state();
        let mut executor = Fixture {
            bad_odd: true,
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(200),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(st.cursor, "C22");
        assert_eq!(st.next_leg, 23);
        assert_eq!(st.done, 12);
        assert_eq!(st.unresolved_count, 11);
        assert_eq!(st.isolated.len(), 11);
        assert!(st.execution_settled);
        assert!(!st.coverage_complete);
        assert_eq!(executor.calls.len(), 12 + 11);
        assert!(st.isolated.values().all(|i| i.state.ls_attempts == 1
            && i.state.kis_attempts == 0
            && i.state.was_isolated));
        let loaded = current_update_state(&root);
        assert_eq!(loaded.cursor, "C22");
        assert_eq!(loaded.unresolved_count, 11);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n14_d_cal0i_terminal_isolation_does_not_pin_next_symbol_or_create_queue() {
        let root_dir = root("cal0i-terminal");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let legs = [weekend_leg(0, "W"), weekend_leg(1, "W")];
        let mut st = state();
        let mut executor = Fixture {
            fail_symbol: Some(legs[0].symbol.symbol.clone()),
            weekend_root: Some(root.clone()),
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!((st.next_leg, st.done), (2, 1));
        assert_eq!(
            st.isolated[&key(&legs[0])].state.coverage_state,
            Coverage::MissingTerminal
        );
        assert_eq!(executor.calls.len(), 2); // immediate isolation, then healthy LS peer
        assert!(executor.calls.iter().all(|(_, p)| *p == Provider::Ls));
        assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(&root)
            .unwrap()
            .snapshot()
            .is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn calreplay_busy_isolates_only_first_coordinate_without_kis() {
        let root_dir = root("calreplay-busy-isolation");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let legs = vec![leg(0), leg(1)];
        let mut st = state();
        let mut executor = Fixture {
            busy_symbol: Some("C00".into()),
            ..Default::default()
        };
        let mut budget = RunBudget::new(20);
        run(&root, &mut st, &legs, &mut executor, &mut budget, &policy())
            .await
            .unwrap();
        assert_eq!(
            executor.calls,
            [("C00".into(), Provider::Ls), ("C01".into(), Provider::Ls)]
        );
        assert_eq!(st.next_leg, 2);
        let busy = st.isolated.get(&key(&legs[0])).unwrap();
        assert_eq!(busy.state.last_error_class, "generation_busy");
        assert_eq!(busy.state.coverage_state, Coverage::MissingRetryable);
        assert_eq!(busy.state.ls_attempts, 1);
        assert_eq!(busy.state.kis_attempts, 0);
        assert!(busy.state.next_retry_at.is_some());
        assert_eq!(busy.busy_retry_count, 1);
        assert_eq!(budget.used, 2);
        let mut st: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        st.isolated
            .get_mut(&key(&legs[0]))
            .unwrap()
            .state
            .next_retry_at = Some("2020-01-01T00:00:00Z".into());
        st.next_leg = 0;
        st.target_date = "2026-09-08".into();
        let mut next_leg = leg(1);
        next_leg.target_date = st.target_date.clone();
        next_leg.bucket_id = st.target_date.clone();
        executor.busy_symbol = None;
        run(
            &root,
            &mut st,
            &[next_leg],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls[2], ("C01".into(), Provider::Ls));
        assert_eq!(executor.called_buckets[2], "2026-09-08");
        assert_eq!(executor.calls[3], ("C00".into(), Provider::Ls));
        assert_eq!(executor.called_buckets[3], "2026-09-04");
        assert_eq!(st.unresolved_count, 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn calreplay_busy_carry_yields_budget_to_current_leg_and_recovers() {
        let root_dir = root("calreplay-busy-carry-budget");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let assert_backoff = |st: &UsUpdateState, count: u32, seconds: i64| {
            let busy = st.isolated.get(&key(&leg(0))).unwrap();
            assert_eq!(busy.busy_retry_count, count);
            let retry =
                chrono::DateTime::parse_from_rfc3339(busy.state.next_retry_at.as_deref().unwrap())
                    .unwrap();
            let attempted = chrono::DateTime::parse_from_rfc3339(&busy.state.last_seen_at).unwrap();
            let delta_ms = (retry - attempted).num_milliseconds();
            assert!(
                (seconds * 1000 - 1000..=seconds * 1000 + 1000).contains(&delta_ms),
                "Busy retry {count}: expected {seconds}s, got {delta_ms}ms"
            );
        };
        let mut st = state();
        let mut executor = Fixture {
            busy_symbol: Some("C00".into()),
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &[leg(0)],
            &mut executor,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await
        .unwrap();
        let mut st: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        assert_backoff(&st, 1, 1);
        st.next_leg = 0;
        st.target_date = "2026-09-08".into();
        let mut current = leg(1);
        current.target_date = st.target_date.clone();
        current.bucket_id = current.target_date.clone();
        // Even due carry must yield the one-call allowance to current work.
        // The next run then retries carry without resending the completed leg.
        st.isolated
            .get_mut(&key(&leg(0)))
            .unwrap()
            .state
            .next_retry_at = Some("2020-01-01T00:00:00Z".into());
        run(
            &root,
            &mut st,
            &[current.clone()],
            &mut executor,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(st.next_leg, 1);
        assert_eq!(st.isolated[&key(&leg(0))].busy_retry_count, 1);
        assert_eq!(executor.calls.last().unwrap().0, "C01");
        run(
            &root,
            &mut st,
            &[current.clone()],
            &mut executor,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(st.next_leg, 1, "C01 must run despite repeated C00 Busy");
        assert!(executor.calls.iter().any(|call| call.0 == "C01"));
        assert_backoff(&st, 2, 2);
        st.isolated
            .get_mut(&key(&leg(0)))
            .unwrap()
            .state
            .next_retry_at = Some("2099-01-01T00:00:00Z".into());
        // Remaining backoff samples inject admission contention, not fake
        // provider sends that exhaust the finite LS/KIS attempt allowance.
        let sent_before_admission_wait = executor.calls.len();
        let carry = leg(0);
        let retry_policy = policy();
        for count in 3..=12 {
            // Keep contention until admission actually finishes. A fixed
            // release timer can win under load and turn this into a no-op.
            let guard = _owner.parse.lock().unwrap();
            let mut budget = RunBudget::new(1);
            let result = one(
                &root,
                &mut st,
                &carry,
                &mut executor,
                &mut budget,
                &retry_policy,
            )
            .await;
            drop(guard);
            assert_eq!(result.unwrap(), Disposition::Settled(false));
            assert_eq!((budget.used, budget.remaining), (0, 1));
            assert_eq!(executor.calls.len(), sent_before_admission_wait);
            assert_backoff(&st, count, (1_i64 << (count - 1).min(9)).min(300));
            let busy = &st.isolated[&key(&leg(0))];
            assert_eq!((busy.state.ls_attempts, busy.state.kis_attempts), (2, 0));
        }
        st.isolated
            .get_mut(&key(&leg(0)))
            .unwrap()
            .state
            .next_retry_at = Some("2020-01-01T00:00:00Z".into());
        executor.busy_symbol = None;
        run(
            &root,
            &mut st,
            &[current],
            &mut executor,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls.len(), sent_before_admission_wait);
        assert!(executor.calls.iter().all(|(_, p)| *p == Provider::Ls));
        assert_eq!(
            st.isolated[&key(&leg(0))].state.coverage_state,
            Coverage::MissingTerminal
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn calreplay_due_carry_after_first_64_eventually_runs() {
        let root_dir = root("calreplay-carry-fairness");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        for i in 0..65 {
            let candidate = leg(i);
            let mut item = fresh(&st, &candidate);
            item.state.execution_state = Execution::Settled;
            item.state.coverage_state = Coverage::MissingRetryable;
            item.state.was_isolated = true;
            item.state.last_error_class = "generation_busy".into();
            item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
            st.isolated.insert(key(&candidate), item);
        }
        let mut executor = Fixture {
            busy_all: true,
            ..Default::default()
        };
        for _ in 0..65 {
            run(
                &root,
                &mut st,
                &[],
                &mut executor,
                &mut RunBudget::new(1),
                &policy(),
            )
            .await
            .unwrap();
            if executor.calls.iter().any(|call| call.0 == "C64") {
                break;
            }
        }
        assert!(executor.calls.iter().any(|call| call.0 == "C64"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn calreplay_legacy_current_leg_is_not_sent_twice_with_carry() {
        let root_dir = root("calreplay-legacy-current-dedup");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        let normalized = leg(0);
        let mut item = fresh(&st, &normalized);
        item.state.execution_state = Execution::Settled;
        item.state.coverage_state = Coverage::MissingRetryable;
        item.state.was_isolated = true;
        item.state.last_error_class = "generation_busy".into();
        item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
        st.isolated.insert(key(&normalized), item);
        persist(&root, &mut st, &RunBudget::new(20)).unwrap();
        let mut st: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        let mut legacy = normalized.clone();
        legacy.target_date.clear();
        legacy.bucket_id.clear();
        let mut executor = Fixture {
            busy_symbol: Some("C00".into()),
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &[legacy],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, [("C00".into(), Provider::Ls)]);
        assert_eq!(executor.called_buckets, [normalized.bucket_id]);
        assert_eq!(st.next_leg, 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n14_d_cal0i_deferred_period_resumes_its_own_checkpoint() {
        let root_dir = root("cal0i-deferred");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = weekend_leg(0, "W");
        let mut st = state();
        st.period_only = true;
        let mut executor = Fixture::default();
        let mut budget = RunBudget::new(1);
        budget.spend_calls(1);
        assert_eq!(
            one(&root, &mut st, &leg, &mut executor, &mut budget, &policy())
                .await
                .unwrap(),
            Disposition::Deferred
        );
        assert!(executor.calls.is_empty());
        assert!(!update_state_path(&root).exists());
        let mut restored = period_update_state(&root);
        assert!(restored.inflight.is_some());
        assert_eq!(
            one(
                &root,
                &mut restored,
                &leg,
                &mut executor,
                &mut RunBudget::new(20),
                &policy()
            )
            .await
            .unwrap(),
            Disposition::Settled(true)
        );
        assert_eq!(executor.calls.len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n14_d_cal0i_isolated_coordinate_recovers_explicitly_without_queue() {
        let root_dir = root("cal0i-recover");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let leg = weekend_leg(0, "W");
        let mut st = isolated_state(&leg, Coverage::MissingTerminal, 2);
        st.isolated.get_mut(&key(&leg)).unwrap().state.next_retry_at = None;
        st.isolated.get_mut(&key(&leg)).unwrap().state.was_isolated = true;
        let mut executor = Fixture::default();
        assert_eq!(
            one(
                &root,
                &mut st,
                &leg,
                &mut executor,
                &mut RunBudget::new(20),
                &policy()
            )
            .await
            .unwrap(),
            Disposition::Settled(true)
        );
        assert_eq!(executor.calls.len(), 1);
        assert!(st.isolated[&key(&leg)].state.coverage_state.is_complete());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n14_d_manual_requested_period_outside_targets_preserves_budget() {
        let root_dir = root("manual-outside-targets");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        crate::collection_targets::set_mode(&root, crate::collection_targets::Market::Us, crate::collection_targets::Mode::List, |_|Ok(())).unwrap();
        let leg = weekend_leg(0,"W");
        let mut st = isolated_state(&leg,Coverage::TargetRemoved,2);
        let item = st.isolated.get_mut(&key(&leg)).unwrap();
        item.state.next_retry_at = None;
        item.state.proof_ids = vec![crate::collection_targets::leg_removed(&root, crate::collection_targets::Market::Us, &leg.symbol.symbol).unwrap()];
        item.state.manual_retry_id=Some("explicit-w".into());
        item.state.manual_retry_total_remaining=Some(27);
        item.state.manual_retry_ls_remaining=Some(24);
        item.state.manual_retry_kis_remaining=Some(3);
        crate::candle_store::collection_gate::control(&root, "drain").unwrap();
        let mut executor=Fixture::default();
        let result=one_with_cycle_reset(&root,&mut st,&leg,&mut executor,&mut RunBudget::new(27),&policy(),true).await.unwrap();
        assert_eq!(result,Disposition::Settled(true));
        assert_eq!(executor.calls.len(),1);
        assert_eq!(executor.physical_caps, [(Provider::Ls, Some(8))]);
        assert_eq!(st.isolated[&key(&leg)].state.manual_retry_total_remaining,Some(19));
        assert!(crate::candle_store::collection_gate::paused(&root));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n14_d_cal0i_manual_y_retry_grants_one_ls_send_after_restart() {
        for succeeds in [true, false] {
            let root_dir = root(if succeeds {
                "cal0i-y-ok"
            } else {
                "cal0i-y-fail"
            });
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let leg = weekend_leg(0, "Y");
            let mut st = isolated_state(&leg, Coverage::FallbackUnsupported, 3);
            let item = st.isolated.get_mut(&key(&leg)).unwrap();
            item.state.next_retry_at = None;
            item.state.manual_retry_id = Some("retry-y".into());
            item.state.manual_retry_ls_budget = 1;
            item.state.manual_retry_ls_remaining = Some(1);
            item.state.manual_retry_kis_remaining = Some(3);
            item.state.manual_retry_total_remaining = Some(4);
            persist(&root, &mut st, &RunBudget::new(27)).unwrap();
            let mut st = current_update_state(&root);
            let mut executor = Fixture {
                fail_symbol: (!succeeds).then(|| leg.symbol.symbol.clone()),
                ..Default::default()
            };
            let disposition = one_with_cycle_reset(
                &root,
                &mut st,
                &leg,
                &mut executor,
                &mut RunBudget::new(27),
                &policy(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(disposition, Disposition::Settled(succeeds));
            assert_eq!(executor.physical_caps, [(Provider::Ls, Some(1))]);
            if !succeeds {
                let failed = &st.isolated[&key(&leg)];
                assert_eq!(failed.state.coverage_state, Coverage::MissingTerminal);
                assert_eq!(failed.state.manual_retry_ls_budget, 0);
            }
            assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(&root)
                .unwrap()
                .snapshot()
                .is_empty());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[tokio::test]
    async fn n7s9_stage2_manual_command_reserves_provider_and_total_physical_budgets() {
        let root_dir = root("manual-physical-budgets");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let leg = leg(7);
        let mut st = state();
        let mut item = fresh(&st, &leg);
        item.state.manual_retry_id = Some("retry-budget".into());
        item.state.manual_retry_ls_remaining = Some(24);
        item.state.manual_retry_kis_remaining = Some(3);
        item.state.manual_retry_total_remaining = Some(27);
        st.isolated.insert(key(&leg), item);
        let mut executor = Fixture {
            fail_symbol: Some(leg.symbol.symbol.clone()),
            ..Default::default()
        };
        let _ = one_with_cycle_reset(
            &root,
            &mut st,
            &leg,
            &mut executor,
            &mut RunBudget::new(27),
            &policy(),
            true,
        )
        .await
        .unwrap();
        let active = st
            .inflight
            .as_ref()
            .or_else(|| st.isolated.get(&key(&leg)))
            .unwrap();
        let ls_reserved: u8 = executor
            .physical_caps
            .iter()
            .filter(|(provider, _)| *provider == Provider::Ls)
            .filter_map(|(_, cap)| *cap)
            .sum();
        let kis_calls = executor
            .physical_caps
            .iter()
            .filter(|(provider, _)| *provider == Provider::Kis)
            .count() as u8;
        assert!(ls_reserved <= 24);
        assert!(kis_calls <= 3);
        assert!(ls_reserved + kis_calls <= 27);
        assert_eq!(
            active.state.manual_retry_ls_remaining,
            Some(24 - ls_reserved)
        );
        assert_eq!(active.state.manual_retry_kis_remaining, Some(3 - kis_calls));
        assert_eq!(
            active.state.manual_retry_total_remaining,
            Some(27 - ls_reserved - kis_calls)
        );
        let encoded = serde_json::to_string(&st).unwrap();
        let reopened: UsUpdateState = serde_json::from_str(&encoded).unwrap();
        let recovered = reopened
            .inflight
            .as_ref()
            .or_else(|| reopened.isolated.get(&key(&leg)))
            .unwrap();
        assert_eq!(
            recovered.state.manual_retry_total_remaining,
            active.state.manual_retry_total_remaining
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn budget_cut_resumes_unsent_legs_without_repeating_completed_members() {
        let root_dir = root("resume");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let legs: Vec<_> = (0..4).map(leg).collect();
        let mut st = state();
        let mut executor = Fixture::default();
        run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(2),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(st.cursor, "C01");
        assert_eq!(st.next_leg, 2);
        assert!(st.resume_pending);
        assert!(!st.coverage_complete);
        assert_eq!(st.inflight.as_ref().unwrap().state.ls_attempts, 0);
        let mut loaded = current_update_state(&root);
        executor.calls.clear();
        run(
            &root,
            &mut loaded,
            &legs,
            &mut executor,
            &mut RunBudget::new(10),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(
            executor
                .calls
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>(),
            ["C02", "C03"]
        );
        assert_eq!(loaded.cursor, "C03");
        assert!(loaded.coverage_complete);
        assert!(!loaded.resume_pending);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn provider_global_breaker_does_not_fan_out_to_kis_or_consume_unsent_attempts() {
        let root_dir = root("global");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let legs: Vec<_> = (0..4).map(leg).collect();
        let mut st = state();
        let mut executor = Fixture {
            global: true,
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, [("C00".into(), Provider::Ls)]);
        assert!(st.cursor.is_empty());
        assert_eq!(st.next_leg, 0);
        assert_eq!(st.isolated.len(), 1);
        assert_eq!(st.isolated.values().next().unwrap().state.ls_attempts, 1);
        assert_eq!(st.stopped_because, "provider_breaker");
        assert!(!st.coverage_complete);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn failed_year_and_minute_isolation_sends_no_kis_and_never_completes() {
        let root_dir = root("unsupported");
        let root = root_dir.as_str().to_owned();
        crate::collection_targets::test_admit(&root, &[], &["C03"]);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        let mut executor = Fixture {
            bad_odd: true,
            ..Default::default()
        };
        let mut year = leg(1);
        year.period = "Y".into();
        year.bucket_id = "2026".into();
        year.tier = UpdateTier::BoundaryCold;
        let mut minute = leg(3);
        minute.period = "1m".into();
        minute.tier = UpdateTier::Hot;
        run(
            &root,
            &mut st,
            &[year, minute],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls.len(), 2);
        assert!(executor.calls.iter().all(|(_, p)| *p == Provider::Ls));
        assert!(st
            .isolated
            .values()
            .all(|i| i.state.coverage_state == Coverage::MissingTerminal));
        assert!(!st.coverage_complete);
        assert_eq!(st.unresolved_count, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn window_and_checkpoint_failure_stop_before_any_transport() {
        let root_dir = root("window");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        let mut executor = Fixture::default();
        let closed = Policy {
            deadline: Some(Instant::now()),
            delays: [StdDuration::ZERO; 2],
        };
        run(
            &root,
            &mut st,
            &[leg(0)],
            &mut executor,
            &mut RunBudget::new(20),
            &closed,
        )
        .await
        .unwrap();
        assert!(executor.calls.is_empty());
        assert!(st.resume_pending);
        assert_eq!(st.stopped_because, "window_exceeded");
        let blocked = Path::new(&root).join("file");
        std::fs::write(&blocked, b"not a directory").unwrap();
        assert!(run(
            blocked.to_str().unwrap(),
            &mut state(),
            &[leg(0)],
            &mut executor,
            &mut RunBudget::new(20),
            &policy()
        )
        .await
        .is_err());
        assert!(executor.calls.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn empty_success_is_isolated_and_old_failed_bucket_retries_independently() {
        let root_dir = root("empty-retry");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        let mut executor = Fixture {
            empty: true,
            ..Default::default()
        };
        run(
            &root,
            &mut st,
            &[leg(0)],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert!(!st.coverage_complete);
        assert_eq!(st.done, 0);
        assert_eq!(st.unresolved_count, 1);
        for item in st.isolated.values_mut() {
            item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
        }
        st.next_leg = 0;
        st.done = 0;
        executor.empty = false;
        executor.calls.clear();
        run(
            &root,
            &mut st,
            &[leg(2)],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(
            executor
                .calls
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>(),
            ["C02", "C00"]
        );
        assert_eq!(st.cursor, "C02");
        assert_eq!(st.unresolved_count, 0);
        assert!(st.coverage_complete);
        std::fs::remove_dir_all(root).unwrap();
    }

    include!("us_candle_update/cal0_tests.rs");

    fn envelope(leg: &UpdateLeg, close: &str) -> Value {
        let raw = serde_json::to_string(&serde_json::json!({"rt_cd":"0","output2":[{
            "xymd":"20260904","open":"100","high":"120","low":"90","clos":close,"tvol":"123"
        }]}))
        .unwrap();
        serde_json::json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),
            "request":{"method":"GET","path":"/uapi/overseas-price/v1/quotations/dailyprice","tr_id":"HHDFS76240000",
                "query":{"AUTH":"","EXCD":"NAS","SYMB":leg.symbol.symbol,"GUBN":"0","BYMD":"20260904","MODP":"1"}}})
    }
    #[tokio::test]
    async fn kis_target_rows_use_adjusted_provenance_and_wal_without_overwriting_ls() {
        let root_dir = root("kis-wal");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let l = leg(0);
        let e = envelope(&l, "105");
        let out = crate::candle_provenance::scope(seed_legacy_kis_fixture(&root, &l, &e))
            .await
            .unwrap();
        assert_eq!(out.proof_ids.len(), 1);
        let path = csv_path(&root, "D", &l.symbol.symbol);
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows[0].source, "kis");
        assert_eq!(rows[0].price_basis, "adjusted");
        let bar = rows[0].candle;
        crate::candle_provenance::scope(async {
            let raw = r#"{"g3204OutBlock1":[{"date":"20260904","open":"100","high":"120","low":"90","close":"105","volume":"123"}]}"#;
            crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                provider:"ls".into(),endpoint_tr:"g3204".into(),raw_response:raw.into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),
                http_status:200,end_proof:Some(crate::candle_ingestion::EndProof::SinglePageContract),..Default::default()
            });
            merge_write(&root,"D",&l.symbol.symbol,&[bar]).await.unwrap();
        }).await;
        assert_eq!(crate::candle_csv::read(&path).unwrap()[0].source, "ls");
        let before = std::fs::read(&path).unwrap();
        let conflict = envelope(&l, "115");
        let error = crate::candle_provenance::scope(seed_legacy_kis_fixture(&root, &l, &conflict))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("basis_mismatch"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let mut bad = e.clone();
        bad["response_sha256"] = serde_json::json!("a".repeat(64));
        assert!(
            crate::candle_provenance::scope(seed_legacy_kis_fixture(&root, &l, &bad))
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn bt120_period_leg(symbol: &str, period: &str, missing: &[&str]) -> UpdateLeg {
        let mut value = leg(0);
        value.symbol.symbol = symbol.into();
        value.period = period.into();
        let labels: BTreeSet<String> = missing.iter().map(|m| m.to_string()).collect();
        value.completion = Some(crate::candle_store::period_completion::PeriodCompletion {
            calendar_start: None,
            start: "2003-12-30".into(),
            end: "2026-09-04".into(),
            allowed: labels.clone(),
            missing: labels,
        });
        value
    }
    fn bt120_settled(st: &UsUpdateState, leg: &UpdateLeg, ls_attempts: u32) -> incremental::Isolation {
        let mut item = fresh(st, leg);
        item.state.execution_state = Execution::Settled;
        item.state.coverage_state = Coverage::MissingTerminal;
        item.state.ls_attempts = ls_attempts;
        item
    }
    fn bt120_reads() -> usize {
        period_completion::RECORD_EXHAUSTED_ROWS_READS.with(|c| c.get())
    }
    fn bt120_reset_reads() {
        period_completion::RECORD_EXHAUSTED_ROWS_READS.with(|c| c.set(0));
    }

    #[test]
    fn bt120_record_exhausted_skips_ineligible_and_cached_isolated_without_disk_reads() {
        let root_dir = root("bt120-skip");
        let root = root_dir.as_str().to_owned();
        let mut st = state();
        let mut new_keys = Vec::new();
        for i in 0..1000usize {
            let l = bt120_period_leg(&format!("B{i:03}"), "Y", &["2026"]);
            let mut item = bt120_settled(&st, &l, 2);
            match i / 250 {
                0 => item.state.last_error_class = "generation_busy".into(),
                1 => item.state.execution_state = Execution::LsInflight,
                2 => {
                    item.state.ls_attempts = 1;
                    item.state.coverage_state = Coverage::MissingRetryable;
                }
                _ if i < 750 + 248 => {
                    st.period_exhausted.insert(
                        format!("B{i:03}:Y"),
                        crate::candle_store::period_completion::PeriodExhaustion {
                            stored_hash: None,
                            allowed: BTreeSet::from(["2026".into()]),
                            missing: BTreeSet::from(["2026".into()]),
                            campaign_id: st.campaign_id.clone(),
                            error_class: "cached".into(),
                        },
                    );
                }
                _ => new_keys.push(format!("B{i:03}:Y")),
            }
            st.isolated.insert(key(&l), item);
        }
        assert_eq!(new_keys.len(), 2);
        bt120_reset_reads();
        period_completion::record_exhausted(&root, &mut st);
        assert_eq!(bt120_reads(), 2, "only the two new candidates may touch the disk");
        assert_eq!(st.period_exhausted.len(), 248 + 2);
        for k in &new_keys {
            assert!(st.period_exhausted.contains_key(k), "{k}");
        }
        assert!(st.period_exhausted.values().filter(|e| e.error_class == "cached").count() == 248);
        bt120_reset_reads();
        period_completion::record_exhausted(&root, &mut st);
        assert_eq!(bt120_reads(), 0, "second pass over the same state is memory-only");
    }

    #[test]
    fn bt120_record_exhausted_preserves_gap_only_manual_retry_and_stale_removal_semantics() {
        let root_dir = root("bt120-semantics");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(&root);
        let raw = serde_json::json!({"rt_cd":"0","output2":[{"stck_bsop_date":"20030102","stck_oprc":"100","stck_hgpr":"1","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"}]}).to_string();
        let mut proof = crate::candle_ingestion::ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: Utc::now().to_rfc3339(),
            http_status: 200,
            ..Default::default()
        };
        let page = crate::provider_bad_rows::ingestion::classify(
            &root,
            "bt120-gap",
            &crate::provider_bad_rows::ingestion::Coordinate {
                market: "kr", venue: "krx", session: "J", symbol: "005930", period: "W",
            },
            &mut proof,
            None,
            |ts| Ok(Some(ts)),
            Utc::now(),
            false,
        )
        .unwrap();
        let bad_id = page.labels[0].bad_item_id.clone().unwrap();
        let mut st = state();
        // (a) one LS attempt, but every missing bucket is a known provider gap.
        let gap = bt120_period_leg("005930", "W", &["2003-W01"]);
        let mut item = bt120_settled(&st, &gap, 1);
        item.state.coverage_state = Coverage::ProviderGapExcluded;
        item.state.provider_bad_rows = vec![bad_id];
        st.isolated.insert(key(&gap), item);
        // (b) cached for this campaign, but a manual retry forces re-evaluation.
        let manual = bt120_period_leg("MAN", "Y", &["2026"]);
        let mut item = bt120_settled(&st, &manual, 2);
        item.state.last_error_class = "provider_deterministic".into();
        item.state.manual_retry_id = Some("manual-1".into());
        st.isolated.insert(key(&manual), item);
        st.period_exhausted.insert("MAN:Y".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::from(["2026".into()]),
            missing: BTreeSet::from(["2026".into()]), campaign_id: st.campaign_id.clone(), error_class: "stale".into(),
        });
        // (c) an earlier campaign's record whose missing set is now empty is removed.
        let healed = bt120_period_leg("HEAL", "Y", &[]);
        let item = bt120_settled(&st, &healed, 2);
        st.isolated.insert(key(&healed), item);
        st.period_exhausted.insert("HEAL:Y".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2026".into()]),
            campaign_id: "older-campaign".into(), error_class: "old".into(),
        });
        // (d) a complete coordinate drops its record without any disk read.
        let done = bt120_period_leg("DONE", "Y", &["2026"]);
        let mut item = bt120_settled(&st, &done, 2);
        item.state.coverage_state = Coverage::CompleteLs;
        st.isolated.insert(key(&done), item);
        st.period_exhausted.insert("DONE:Y".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2026".into()]),
            campaign_id: "older-campaign".into(), error_class: "old".into(),
        });
        // (c') not insert-eligible (W, no KIS, MissingRetryable) yet a cached record
        // from an earlier campaign exists: it must still be read and cleared once healed.
        let stale = bt120_period_leg("STALE", "W", &[]);
        let mut item = bt120_settled(&st, &stale, 2);
        item.state.coverage_state = Coverage::MissingRetryable;
        st.isolated.insert(key(&stale), item);
        st.period_exhausted.insert("STALE:W".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2003-W01".into()]),
            campaign_id: "older-campaign".into(), error_class: "old".into(),
        });
        // (e) one LS attempt and a gap-state with bad rows, but nothing is missing so
        // gap_only is false: the existing record must be kept, not cleared.
        let kept = bt120_period_leg("KEEP", "W", &[]);
        let mut item = bt120_settled(&st, &kept, 1);
        item.state.coverage_state = Coverage::ProviderGapUnhandled;
        item.state.provider_bad_rows = vec![st.isolated[&key(&gap)].state.provider_bad_rows[0].clone()];
        st.isolated.insert(key(&kept), item);
        st.period_exhausted.insert("KEEP:W".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2003-W01".into()]),
            campaign_id: "older-campaign".into(), error_class: "kept".into(),
        });
        // (c'') same as (c') but the plan still has a missing bucket: the disk read
        // must happen and an empty store leaves the earlier record in place.
        let nstale = bt120_period_leg("NSTALE", "W", &["2003-W01"]);
        let mut item = bt120_settled(&st, &nstale, 2);
        item.state.coverage_state = Coverage::MissingRetryable;
        st.isolated.insert(key(&nstale), item);
        st.period_exhausted.insert("NSTALE:W".into(), crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2003-W01".into()]),
            campaign_id: "older-campaign".into(), error_class: "old".into(),
        });
        bt120_reset_reads();
        period_completion::record_exhausted(&root, &mut st);
        assert_eq!(bt120_reads(), 3, "gap, manual retry and non-empty stale read; complete and empty plans do not");
        assert!(st.period_exhausted.contains_key("NSTALE:W"), "non-empty missing without stored rows stays unresolved");
        assert!(!st.period_exhausted.contains_key("STALE:W"));
        assert_eq!(st.period_exhausted["KEEP:W"].error_class, "kept");
        assert_eq!(st.period_exhausted["005930:W"].error_class, "provider_row_excluded");
        assert_eq!(st.period_exhausted["MAN:Y"].error_class, "provider_deterministic");
        assert!(!st.period_exhausted.contains_key("HEAL:Y"));
        assert!(!st.period_exhausted.contains_key("DONE:Y"));
    }

    #[test]
    fn bt120_record_exhausted_reads_zero_files_when_plan_missing_is_empty() {
        let root_dir = root("bt120-empty-missing");
        let root = root_dir.as_str().to_owned();
        let mut st = state();
        let mut n = 0usize;
        let mut add = |st: &mut UsUpdateState, period: &str, ls: u32, f: &dyn Fn(&mut incremental::Isolation)| {
            let l = bt120_period_leg(&format!("E{n:04}"), period, &[]);
            n += 1;
            let mut item = bt120_settled(st, &l, ls);
            f(&mut item);
            st.isolated.insert(key(&l), item);
        };
        for _ in 0..400 {
            add(&mut st, "Y", 2, &|i| i.state.last_error_class = "provider_empty".into());
        }
        for i in 0..200 {
            let period = ["W", "M", "Y"][i % 3];
            add(&mut st, period, 1, &|it| {
                it.state.coverage_state = Coverage::ProviderGapUnhandled;
                it.state.provider_bad_rows = vec!["bad-1".into()];
            });
        }
        for i in 0..700 {
            add(&mut st, ["W", "M"][i % 2], 2, &|_| {});
        }
        for i in 0..200 {
            add(&mut st, "Y", 2, &|it| {
                if i % 2 == 0 {
                    it.state.last_error_class = "generation_busy".into();
                } else {
                    it.state.execution_state = Execution::LsInflight;
                }
            });
        }
        let old = |class: &str| crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2003-W01".into()]),
            campaign_id: "older-campaign".into(), error_class: class.into(),
        };
        let stale = bt120_period_leg("STALE", "W", &[]);
        let item = bt120_settled(&st, &stale, 2);
        st.isolated.insert(key(&stale), item);
        st.period_exhausted.insert("STALE:W".into(), old("old"));
        let kept = bt120_period_leg("KEEP", "W", &[]);
        let mut item = bt120_settled(&st, &kept, 1);
        item.state.coverage_state = Coverage::ProviderGapUnhandled;
        item.state.provider_bad_rows = vec!["bad-1".into()];
        st.isolated.insert(key(&kept), item);
        st.period_exhausted.insert("KEEP:W".into(), old("kept"));
        assert_eq!(st.isolated.len(), 1502);
        bt120_reset_reads();
        period_completion::record_exhausted(&root, &mut st);
        assert_eq!(bt120_reads(), 0, "empty plan.missing must never touch the disk");
        assert!(!st.period_exhausted.contains_key("STALE:W"));
        assert_eq!(st.period_exhausted["KEEP:W"].error_class, "kept");
        assert_eq!(st.period_exhausted.len(), 1);
    }

    #[tokio::test]
    async fn bt120_record_exhausted_disk_read_heals_and_keeps_one_attempt_gap_record() {
        let root_dir = root("bt120-disk-read");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let healed = bt120_period_leg("HEALED", "W", &["2003-W01"]);
        let keep2 = bt120_period_leg("KEEPTWO", "W", &["2003-W01"]);
        for l in [&healed, &keep2] {
            let l = l.clone();
            let root = root.clone();
            crate::candle_provenance::scope(async move {
                let raw = serde_json::json!({"rsp_cd":"00000","g3204OutBlock1":[{
                    "date":"20030102","open":"100","high":"110","low":"90","close":"105","volume":"1"
                }]}).to_string();
                crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                    provider:"ls".into(), endpoint_tr:"g3204".into(),
                    response_hash:crate::candle_csv::sha(raw.as_bytes()), raw_response:raw,
                    response_at:Utc::now().to_rfc3339(), http_status:200, ..Default::default()
                });
                let ts = NaiveDate::from_ymd_opt(2003, 1, 2).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
                merge_write(&root, "W", &l.symbol.symbol, &[Candle::new(ts,100.,110.,90.,105.,1.)]).await.unwrap();
            }).await;
        }
        let mut st = state();
        let old = |class: &str| crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None, allowed: BTreeSet::new(), missing: BTreeSet::from(["2003-W01".into()]),
            campaign_id: "older-campaign".into(), error_class: class.into(),
        };
        // HEALED: two attempts, the stored bar now covers the missing bucket -> record removed.
        let mut item = bt120_settled(&st, &healed, 2);
        item.state.coverage_state = Coverage::MissingRetryable;
        st.isolated.insert(key(&healed), item);
        st.period_exhausted.insert("HEALED:W".into(), old("old"));
        // KEEP2: one attempt and a gap state, bucket covered on disk -> gap_only is false,
        // so the record must be kept rather than removed as healed.
        let mut item = bt120_settled(&st, &keep2, 1);
        item.state.coverage_state = Coverage::ProviderGapUnhandled;
        item.state.provider_bad_rows = vec!["bad-1".into()];
        st.isolated.insert(key(&keep2), item);
        st.period_exhausted.insert("KEEPTWO:W".into(), old("kept"));
        bt120_reset_reads();
        period_completion::record_exhausted(&root, &mut st);
        assert_eq!(bt120_reads(), 2, "one disk read per non-empty plan");
        assert!(!st.period_exhausted.contains_key("HEALED:W"));
        assert_eq!(st.period_exhausted["KEEPTWO:W"].error_class, "kept");
    }

    #[tokio::test]
    async fn bt120_run_completion_persists_once_with_final_coverage_and_unresolved_count() {
        let root_dir = root("bt120-once");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let legs = vec![leg(0)];
        let mut st = state();
        let mut fixture = Fixture::default();
        let (result, metrics) = update_metrics::scope(run_inner(
            &root, &mut st, &legs, &mut fixture, &mut RunBudget::new(20), &policy(),
        ))
        .await;
        result.unwrap();
        assert!(st.finished_at.is_some() && st.coverage_complete, "{st:?}");
        assert_eq!((st.unresolved_count, st.stopped_because.as_str()), (0, "finished"));
        // Measured: 4 persists while the single leg runs/settles + 1 run-end persist = 5;
        // a duplicate run-end persist makes it 6.
        assert_eq!(metrics.checkpoint_writes, 5, "{metrics:?}");
        let stored: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        assert!(stored.finished_at.is_some() && stored.coverage_complete);
        assert_eq!(stored.unresolved_count, 0);
    }

    // BT #154 재현: 미장 일봉 겹침 응답이 옛 배율 이력 위에 새 배율로 들어올 때
    // 현재 코드가 거절·경고 없이 덮어쓰는지 실제 수집 경로(Production executor →
    // update_symbol_period → merge_write_for_symbol → WAL Upsert)로 확인한다.
    // 수리 후에는 이 시험의 기대를 basis_mismatch 거절·파일 불변·basis_change
    // 기록(다시 받기 목록)으로 뒤집는다.
    pub(super) fn bt154_row(date: &str, close: f64) -> Value {
        serde_json::json!({
            "date": date, "open": close, "high": close + 1.0, "low": close - 1.0,
            "close": close, "volume": 10.0
        })
    }

    pub(super) async fn bt154_mock_ls(
        rows: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_mock = seen.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(|| async {
                axum::Json(serde_json::json!({"key_pool":"v1","trs":{
                    "g3204":{"healthy_keys":1,"unique_keys":1},
                    "g3203":{"healthy_keys":1,"unique_keys":1}}}))
            }))
            .route("/v2/execute", axum::routing::post(
                move |axum::Json(request): axum::Json<Value>| {
                    let seen = seen_mock.clone();
                    let rows = rows.clone();
                    async move {
                        seen.lock().unwrap().push(request);
                        let rows = rows.lock().unwrap().clone();
                        axum::Json(serde_json::json!({
                            "status":200,
                            "headers":{"tr_cont":"N"},
                            "payload":{"rsp_cd":"00000","g3204OutBlock":{"cts_date":"99999999","cts_info":"999999","s_time":"093000","e_time":"160000"},"g3204OutBlock1":rows},
                            "sent_at":"2026-12-15T00:00:00Z",
                            "attempts":1,"result":"success","outcome_unknown":false
                        }))
                    }
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen, server)
    }

    struct Bt154CampaignHook {
        root: String,
        armed: std::sync::atomic::AtomicBool,
        lease: std::sync::Mutex<Option<crate::candle_store::collection_gate::UsCampaign>>,
    }

    async fn bt154_mock_ls_with_campaign_hook(
        rows: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        hook: std::sync::Arc<Bt154CampaignHook>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_mock = seen.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(|| async {
                axum::Json(serde_json::json!({"key_pool":"v1","trs":{
                    "g3204":{"healthy_keys":1,"unique_keys":1},
                    "g3203":{"healthy_keys":1,"unique_keys":1}}}))
            }))
            .route("/v2/execute", axum::routing::post(
                move |axum::Json(request): axum::Json<Value>| {
                    let seen = seen_mock.clone();
                    let rows = rows.clone();
                    let hook = hook.clone();
                    async move {
                        seen.lock().unwrap().push(request);
                        if hook.armed.load(std::sync::atomic::Ordering::SeqCst) {
                            let mut slot = hook.lease.lock().unwrap();
                            if slot.is_none() {
                                *slot = Some(
                                    crate::candle_store::collection_gate::us_campaign(&hook.root, None)
                                        .unwrap(),
                                );
                            }
                        }
                        let rows = rows.lock().unwrap().clone();
                        axum::Json(serde_json::json!({
                            "status":200,
                            "headers":{"tr_cont":"N"},
                            "payload":{"rsp_cd":"00000","g3204OutBlock":{"cts_date":"99999999","cts_info":"999999","s_time":"093000","e_time":"160000"},"g3204OutBlock1":rows},
                            "sent_at":"2026-12-15T00:00:00Z",
                            "attempts":1,"result":"success","outcome_unknown":false
                        }))
                    }
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen, server)
    }

    fn bt154_engine(root: &str, url: &str) -> std::sync::Arc<EngineState> {
        std::sync::Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(url)),
            candle_ingestion: std::sync::Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: url.into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        })
    }

    async fn bt154_run_production(
        root: &str,
        state: &std::sync::Arc<EngineState>,
        st: &mut UsUpdateState,
        leg: &UpdateLeg,
    ) -> Disposition {
        let mut executor = Production {
            state,
            regular_target: leg.target_date.clone(),
            weekend_now: None,
        };
        let mut budget = RunBudget::new(50);
        one(root, st, leg, &mut executor, &mut budget, &policy())
            .await
            .unwrap()
    }

    struct ObservedProduction<'a> {
        state: &'a std::sync::Arc<EngineState>,
        regular_target: String,
        weekend_now: Option<i64>,
        seen: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
    }
    impl std::clone::Clone for ObservedProduction<'_> {
        fn clone(&self) -> Self {
            Self {
                state: self.state,
                regular_target: self.regular_target.clone(),
                weekend_now: self.weekend_now,
                seen: self.seen.clone(),
            }
        }
    }
    impl Executor for ObservedProduction<'_> {
        fn fork(&self) -> Option<Self> {
            Some(self.clone())
        }
        fn observation_target(&self) -> Option<&str> {
            Some(&self.regular_target)
        }
        fn execute<'a>(
            &'a mut self,
            leg: &'a UpdateLeg,
            provider: Provider,
            budget: &'a mut RunBudget,
            max_physical_attempts: Option<u8>,
        ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
            let state = self.state;
            let regular_target = self.regular_target.clone();
            let weekend_now = self.weekend_now;
            let seen = self.seen.clone();
            Box::pin(async move {
                let mut inner = Production {
                    state,
                    regular_target,
                    weekend_now,
                };
                let result = inner
                    .execute(leg, provider, budget, max_physical_attempts)
                    .await;
                if let Ok(outcome) = &result {
                    seen.lock().unwrap().push(outcome.observed_target_stored);
                }
                result
            })
        }
    }

    #[tokio::test]
    async fn d573_us_daily_settled_observation_commits_and_dedups_retry() {
        let root_dir = crate::test_temp::TestTempDir::new("d573-us-obs");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        crate::provider_bad_rows::tests::initialize(&root);
        let record = crate::us_ticker_identity::coords::register_or_observe_symbol(
            &root, "C00", "NAS", None, None, None, Utc::now(),
        )
        .unwrap();
        let key_text = record.security_key().as_str().to_owned();
        let mut l = leg(0);
        l.security_key = Some(key_text.clone());
        l.symbol.security_key = Some(key_text.clone());
        l.target_date = "2026-12-18".into();
        l.bucket_id = "2026-12-18".into();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20261218", 100.0),
            bt154_row("20261221", 105.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows).await;
        let engine = bt154_engine(&root, &url);
        let by_id =
            crate::us_ticker_identity::coords::by_id_csv_path(&root, "D", record.security_key())
                .unwrap();
        let pre = crate::us_session::local_naive_to_epoch(
            NaiveDate::from_ymd_opt(2026, 12, 22)
                .unwrap()
                .and_hms_opt(5, 54, 0)
                .unwrap(),
        );
        let post = crate::us_session::local_naive_to_epoch(
            NaiveDate::from_ymd_opt(2026, 12, 22)
                .unwrap()
                .and_hms_opt(13, 30, 0)
                .unwrap(),
        );
        let dates = |path: &std::path::Path| -> Vec<String> {
            crate::candle_csv::read(path)
                .unwrap()
                .into_iter()
                .map(|row| {
                    DateTime::from_timestamp(row.candle.ts, 0)
                        .unwrap()
                        .date_naive()
                        .to_string()
                })
                .collect()
        };

        // 05:54 ET before the 09:30 ET settlement boundary: only the frozen
        // 12-18 target is stored; 12-21 is observed into daily_retries.
        let mut pre_state = UsUpdateState {
            campaign_id: "d573-us-obs-pre".into(),
            target_date: "2026-12-18".into(),
            ..Default::default()
        };
        let pre_flags = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut pre_exec = ObservedProduction {
            state: &engine,
            regular_target: "2026-12-21".into(),
            weekend_now: Some(pre),
            seen: pre_flags.clone(),
        };
        let mut pre_budget = RunBudget::new(50);
        assert_eq!(
            one(&root, &mut pre_state, &l, &mut pre_exec, &mut pre_budget, &policy())
                .await
                .unwrap(),
            Disposition::Settled(true)
        );
        assert_eq!(*pre_flags.lock().unwrap(), vec![false]);
        assert_eq!(dates(&by_id), vec!["2026-12-18"]);
        assert_eq!(pre_state.daily_retries.len(), 1);
        assert_eq!(
            (
                pre_state.daily_retries[0].symbol.as_str(),
                pre_state.daily_retries[0].trading_date.as_str(),
            ),
            ("C00", "2026-12-21")
        );

        // 13:30 ET after settlement: the observed 12-21 row commits in the same
        // outcome, no duplicate retry is enqueued, and any existing retry is removed.
        let mut post_state = UsUpdateState {
            campaign_id: "d573-us-obs-post".into(),
            target_date: "2026-12-18".into(),
            daily_retries: vec![UsDailyRetry {
                symbol: "C00".into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                trading_date: "2026-12-21".into(),
                retry_at: "2099-01-01T00:00:00Z".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let post_flags = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut post_exec = ObservedProduction {
            state: &engine,
            regular_target: "2026-12-21".into(),
            weekend_now: Some(post),
            seen: post_flags.clone(),
        };
        let mut post_budget = RunBudget::new(50);
        assert_eq!(
            one(&root, &mut post_state, &l, &mut post_exec, &mut post_budget, &policy())
                .await
                .unwrap(),
            Disposition::Settled(true)
        );
        assert_eq!(*post_flags.lock().unwrap(), vec![true]);
        assert_eq!(
            dates(&by_id),
            vec!["2026-12-18".to_string(), "2026-12-21".to_string()]
        );
        assert!(
            post_state.daily_retries.is_empty(),
            "stored observed target must remove the duplicate retry: {:?}",
            post_state.daily_retries
        );
        assert_eq!(seen.lock().unwrap().len(), 2);
        server.abort();
        let _ = server.await;
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn bt154_repro_us_daily_overlap_scale_change_is_rejected_as_basis_mismatch() {
        let root_dir = root("bt154-us-d");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(&root, &url);
        let l = leg(0);
        let mut st = state();
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(true)
        );
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        let before = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            before.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );

        // 새 배율 응답: 겹친 09-04 만 5:4 분할(100 -> 80, 정확히 20% 이탈)이고
        // 09-03 은 응답에 없다.
        *rows.lock().unwrap() = vec![bt154_row("20260904", 80.0)];
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(false)
        );
        let after = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            after.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![100.0, 100.0],
            "basis_mismatch must hold the whole merge"
        );
        let item = &st.isolated[&key(&l)];
        assert_eq!(item.state.last_error_class, "basis_mismatch");
        assert!(item.state.was_isolated && item.state.resolved_at.is_none());
        let detail = item.state.basis_change.as_ref().expect("basis change detail");
        assert_eq!(detail.ratio, Some(0.8));
        assert_eq!(detail.reference_bucket.as_deref(), Some("2026-09-04"));
        assert_eq!(detail.issue_kind.as_deref(), Some("basis_other"));
        // BT #150 활성 목록(다시 받기 필요)에 미장 행이 그대로 노출된다.
        let active = crate::basis_change::load_active_changes(&root);
        assert_eq!(active.len(), 1, "{active:?}");
        assert_eq!(
            (
                active[0].market.as_str(),
                active[0].venue.as_str(),
                active[0].symbol.as_str(),
                active[0].period.as_str(),
                active[0].issue_kind.as_str(),
                active[0].ratio,
                active[0].reference_bucket.as_deref(),
            ),
            ("us", "us", "C00", "D", "basis_other", Some(0.8), Some("2026-09-04"))
        );
        assert!(!active[0].receiving);
        assert_eq!(seen.lock().unwrap().len(), 2);
        server.abort();
        let _ = server.await;
    }

    /// Run US switch-dependent tests in a child test process with the market
    /// switch set only there, so parallel tests in the parent process never see it.
    fn bt154_spawn_us_child(test_name: &str) -> bool {
        if std::env::var("BT154_US_CHILD").is_ok() {
            return true;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("us_candle_store::incremental::tests::{test_name}"),
                "--nocapture",
            ])
            .env("BT154_US_CHILD", "1")
            .env("US_CANDLE_UPDATE_ENABLED", "true")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        false
    }

    #[tokio::test]
    async fn bt154_d548_us_daily_one_percent_change_auto_reimports_and_clears_list() {
        if !bt154_spawn_us_child("bt154_d548_us_daily_one_percent_change_auto_reimports_and_clears_list") {
            return;
        }
        let root_dir = root("bt154-us-d-auto");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        crate::provider_bad_rows::tests::initialize(&root);
        let catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(&root, &url);
        let l = leg(0);
        let mut st = state();
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(true)
        );
        // D548: 20% 잠정 기준 폐기. 1% 배당 조정(반올림 0.00005 초과)은 기존
        // 파일을 보존한 채 basis_mismatch 로 격리되고 자동 재수신 큐에 적재된다.
        *rows.lock().unwrap() = vec![bt154_row("20260904", 99.0)];
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(false)
        );
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        let held = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            held.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![100.0, 100.0],
            "basis_mismatch must hold the whole merge"
        );
        let item = &st.isolated[&key(&l)];
        assert_eq!(item.state.last_error_class, "basis_mismatch");
        let active = crate::basis_change::load_active_changes(&root);
        assert_eq!(active.len(), 1, "{active:?}");
        assert_eq!(active[0].auto_reimport.as_deref(), Some("reimporting"));
        // 30초 자동 큐 worker 1회: 기존 U10 collect/apply/settle 로 전 기간을
        // 새 기준(99)으로 통째 교체하고 목록·경고를 해소한다.
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let processed = crate::candle_store::basis_reimport::process_once_at(
            &engine,
            DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
        )
        .await
        .unwrap();
        assert_eq!(processed, 1);
        let after = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            after.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![99.0, 99.0],
            "automatic reimport must replace the full stored history"
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        assert!(
            crate::candle_store::basis_reimport::status_snapshot(&root).is_empty(),
            "successful automatic settlement clears the queue entry"
        );
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 3, "initial fetch, mismatch refresh, U10 full walk");
        assert_eq!(requests[2]["body"]["g3204InBlock"]["sdate"], "19850101");
        assert_eq!(requests[2]["body"]["g3204InBlock"]["edate"], "20260904");
        drop(requests);
        server.abort();
        let _ = server.await;
    }

    async fn bt154_seed_us_daily_mismatch_with_state(root: &str, label: &str) -> (
        std::sync::Arc<EngineState>,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
        UsUpdateState,
        UpdateLeg,
    ) {
        let _ = label;
        crate::collection_targets::test_admit(root, &[], &["C00"]);
        crate::provider_bad_rows::tests::initialize(root);
        let catalog = Path::new(root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(root, &url);
        let l = leg(0);
        let mut st = state();
        assert_eq!(
            bt154_run_production(root, &engine, &mut st, &l).await,
            Disposition::Settled(true)
        );
        *rows.lock().unwrap() = vec![bt154_row("20260904", 99.0)];
        assert_eq!(
            bt154_run_production(root, &engine, &mut st, &l).await,
            Disposition::Settled(false)
        );
        (engine, rows, seen, server, st, l)
    }

    async fn bt154_seed_us_daily_mismatch(root: &str, label: &str) -> (
        std::sync::Arc<EngineState>,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let (engine, rows, seen, server, _, _) = bt154_seed_us_daily_mismatch_with_state(root, label).await;
        (engine, rows, seen, server)
    }

    fn bt154_queue_json(root: &str) -> Value {
        serde_json::from_slice(
            &std::fs::read(
                Path::new(root).join("candle-ingestion/basis-reimport/queue.json"),
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn bt154_d548_us_daily_failure_retries_three_times_then_lists_failed() {
        if !bt154_spawn_us_child("bt154_d548_us_daily_failure_retries_three_times_then_lists_failed") {
            return;
        }
        let root_dir = root("bt154-us-d-fail");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, rows, seen, server) = bt154_seed_us_daily_mismatch(&root, "fail").await;
        // U10 수신이 실패하도록 빈 응답으로 만든다.
        *rows.lock().unwrap() = Vec::new();
        let t0 = DateTime::parse_from_rfc3339("2026-12-15T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, t0)
                .await
                .unwrap(),
            1
        );
        let q = bt154_queue_json(&root);
        let item = &q["items"]["us:us:C00:D"];
        assert_eq!(item["state"], "queued");
        assert_eq!(item["attempts"], 1);
        let next1 = DateTime::parse_from_rfc3339(item["next_attempt_at"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!((next1 - t0).num_seconds(), 300);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(
                &engine,
                t0 + chrono::Duration::seconds(299)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, next1)
                .await
                .unwrap(),
            1
        );
        let q = bt154_queue_json(&root);
        let item = &q["items"]["us:us:C00:D"];
        assert_eq!(item["state"], "queued");
        assert_eq!(item["attempts"], 2);
        let next2 = DateTime::parse_from_rfc3339(item["next_attempt_at"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!((next2 - next1).num_seconds(), 1800);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, next2)
                .await
                .unwrap(),
            1
        );
        let q = bt154_queue_json(&root);
        let item = &q["items"]["us:us:C00:D"];
        assert_eq!(item["state"], "failed");
        assert_eq!(item["attempts"], 3);
        assert!(item["last_error"].as_str().is_some_and(|e| !e.is_empty()));
        let active = crate::basis_change::load_active_changes(&root);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].auto_reimport.as_deref(), Some("failed"));
        let calls_after_failure = seen.lock().unwrap().len();
        for hours in [1, 6, 24] {
            assert_eq!(
                crate::candle_store::basis_reimport::process_once_at(
                    &engine,
                    t0 + chrono::Duration::hours(hours)
                )
                .await
                .unwrap(),
                0
            );
        }
        assert_eq!(seen.lock().unwrap().len(), calls_after_failure, "failed item is terminal");
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt154_d548_daily_budget_does_not_block_regular_update_or_other_provider() {
        if !bt154_spawn_us_child("bt154_d548_daily_budget_does_not_block_regular_update_or_other_provider") {
            return;
        }
        let root_dir = root("bt154-us-d-budget");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, _rows, seen, server) = bt154_seed_us_daily_mismatch(&root, "budget").await;
        // 자동 큐의 일일 LS 예산을 소진하되 정기 갱신 체크포인트/예산과는
        // 무관함을 확인한다.
        let before_progress = std::fs::read(Path::new(&root).join("candle-store/_us_update.json")).unwrap();
        let queue_path = Path::new(&root).join("candle-ingestion/basis-reimport/queue.json");
        let mut q = bt154_queue_json(&root);
        q["ls_calls_used"] = serde_json::json!(crate::candle_store::basis_reimport::DAILY_CALL_CAP);
        q["budget_day"] = serde_json::json!(Utc::now().format("%Y-%m-%d").to_string());
        std::fs::write(&queue_path, serde_json::to_string_pretty(&q).unwrap()).unwrap();
        let calls_before = seen.lock().unwrap().len();
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, Utc::now())
                .await
                .unwrap(),
            0
        );
        let after = bt154_queue_json(&root);
        assert_eq!(after["items"]["us:us:C00:D"]["attempts"], 0);
        assert_eq!(after["items"]["us:us:C00:D"]["state"], "queued");
        assert_eq!(seen.lock().unwrap().len(), calls_before);
        let waiting = crate::basis_change::load_active_changes(&root);
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].auto_reimport.as_deref(), Some("reimporting"),
            "budget-waiting item stays visible as automatic reimport in progress");
        let summary_dir = crate::test_temp::TestTempDir::new("bt154-budget-summary");
        let summary_root = summary_dir.to_str().unwrap();
        let mut us_state = UpdateCoordinateState {
            campaign_id: "campaign-current".into(),
            asset: "equity".into(),
            market: "us".into(),
            venue: "regular".into(),
            symbol: "C00".into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-09-04".into(),
            basis_change: Some(crate::basis_change::BasisChange {
                detected_at: "2026-12-15T03:00:00Z".into(),
                reference_bucket: Some("2026-09-04".into()),
                ratio: Some(0.99),
                issue_kind: Some("basis_other".into()),
            }),
            last_error_class: "basis_mismatch".into(),
            last_error: "basis_mismatch: LS adjusted-price overlap close differs".into(),
            coverage_state: Coverage::MissingRetryable,
            execution_state: Execution::Settled,
            resolved_at: None,
            was_isolated: true,
            ..Default::default()
        };
        us_state.asset = "equity".into();
        crate::ingestion_observability::write_basis_summary_fixture(
            summary_root,
            false,
            &serde_json::to_value(&us_state).unwrap(),
        );
        let summary_queue_path =
            Path::new(summary_root).join("candle-ingestion/basis-reimport/queue.json");
        std::fs::create_dir_all(summary_queue_path.parent().unwrap()).unwrap();
        std::fs::write(&summary_queue_path, serde_json::to_string_pretty(&after).unwrap()).unwrap();
        let summary = crate::ingestion_observability::summary_handler_for_test(summary_root).await;
        let item = &summary["basis_changes"]["items"][0];
        assert_eq!(summary["basis_changes"]["total"], 1, "{summary}");
        assert_eq!(item["symbol"], "C00", "{summary}");
        assert_eq!(item["auto_reimport"], "reimporting", "budget wait: automatic reimport in progress: {summary}");
        assert_eq!(
            std::fs::read(Path::new(&root).join("candle-store/_us_update.json")).unwrap(),
            before_progress,
            "automatic queue must not touch regular update checkpoint/budget"
        );
        // 공급사 예산 분리: LS 소진 상태에서도 KIS 항목은 예약 가능하다.
        let mut kr = crate::candle_store::basis_reimport::QueueFile {
            budget_day: q["budget_day"].as_str().unwrap().to_string(),
            ls_calls_used: crate::candle_store::basis_reimport::DAILY_CALL_CAP,
            ..Default::default()
        };
        kr.items.insert(
            "kr:krx:005930:D".into(),
            crate::candle_store::basis_reimport::QueueItem {
                coordinate: "candle-store/krx/D/005930.csv".into(),
                market: "kr".into(),
                venue: "krx".into(),
                symbol: "005930".into(),
                security_key: None,
                period: "D".into(),
                start: "19850101".into(),
                target: "20260904".into(),
                detected_at: "2026-12-15T03:00:00Z".into(),
                state: crate::candle_store::basis_reimport::QueueState::Queued,
                attempts: 0,
                next_attempt_at: None,
                run_id: None,
                last_error: None,
                updated_at: "2026-12-15T03:00:00Z".into(),
                reserved_calls: 0,
                episode_id: crate::candle_wal::tx_id(),
                defer_reason: None,
                defer_since: None,
            },
        );
        // reconcile removes entries without active checkpoint markers, so write
        // a KR active checkpoint marker for this budget-only probe.
        let mut progress = crate::candle_store::UpdateProgress::default();
        let state = UpdateCoordinateState {
            campaign_id: "budget-kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-09-04".into(),
            basis_change: Some(crate::basis_change::BasisChange {
                detected_at: "2026-12-15T03:00:00Z".into(),
                reference_bucket: Some("2026-09-04".into()),
                ratio: Some(0.99),
                issue_kind: Some("basis_other".into()),
            }),
            last_error_class: "basis_mismatch".into(),
            coverage_state: Coverage::MissingRetryable,
            execution_state: Execution::Settled,
            resolved_at: None,
            was_isolated: true,
            ..Default::default()
        };
        progress.coordinates.insert("budget-kr:equity:kr:krx:005930:D:D:2026-09-04".into(), state);
        std::fs::write(
            Path::new(&root).join("candle-store/_update.json"),
            serde_json::to_string(&progress).unwrap(),
        )
        .unwrap();
        // save_queue is private; keep the same queue shape via existing file
        // replacement and verify provider split through selection + reservation.
        std::fs::write(&queue_path, serde_json::to_string_pretty(&kr).unwrap()).unwrap();
        // KR execution is expected to fail fast (gateway URL is the LS mock), but
        // only after reservation; wait on lock-free read of queue attempts.
        let _ = crate::candle_store::basis_reimport::process_once_at(&engine, Utc::now()).await;
        let after = bt154_queue_json(&root);
        assert_eq!(
            after["items"]["kr:krx:005930:D"]["attempts"], 1,
            "KIS budget remains independently available while LS is exhausted"
        );
        assert_eq!(after["items"]["us:us:C00:D"]["attempts"], 0);
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt154_d548_campaign_checkpoint_does_not_resurrect_settled_basis() {
        if !bt154_spawn_us_child("bt154_d548_campaign_checkpoint_does_not_resurrect_settled_basis") {
            return;
        }
        let root_dir = root("bt154-us-d-campaign-race");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, rows, seen, server, mut st, _l) =
            bt154_seed_us_daily_mismatch_with_state(&root, "campaign-race").await;
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        // 실시간 캠페인이 게이트를 쥐고 있어도 수집은 maintenance 밖에서 진행되고
        // 적용 창은 drain 대기한다. 캠페인의 다음 정상 체크포인트 저장이 자동 정산을
        // 되살리지 않아야 하며, 캠페인이 끝나면 같은 manifest로 한 번에 적용한다.
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        let calls_before = seen.lock().unwrap().len();
        let now = DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let task_engine = engine.clone();
        let handle = tokio::spawn(async move {
            crate::candle_store::basis_reimport::process_once_at(&task_engine, now).await
        });
        tokio::time::timeout(StdDuration::from_secs(5), async {
            loop {
                if crate::candle_store::collection_gate::auto_maintenance_snapshot(&root).is_some() {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("automatic collection reached its maintenance wait");
        let snapshot = crate::candle_store::collection_gate::auto_maintenance_snapshot(&root).unwrap();
        assert!(!snapshot.applying);
        assert_eq!(snapshot.targets, 1);
        let q = bt154_queue_json(&root);
        assert_eq!(q["items"]["us:us:C00:D"]["attempts"], 0);
        assert_eq!(q["items"]["us:us:C00:D"]["state"], "queued");
        assert!(q["items"]["us:us:C00:D"]["run_id"].as_str().is_some());
        assert_eq!(seen.lock().unwrap().len(), calls_before + 1);
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );
        // Simulate the campaign's next normal checkpoint write while the wait is pending.
        persist(&root, &mut st, &mut RunBudget::new(20)).unwrap();
        assert_eq!(crate::basis_change::load_active_changes(&root).len(), 1);
        drop(campaign);
        let processed = tokio::time::timeout(StdDuration::from_secs(5), handle)
            .await
            .expect("maintenance wait ended after campaign release")
            .unwrap()
            .unwrap();
        assert_eq!(processed, 1);
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        assert_eq!(seen.lock().unwrap().len(), calls_before + 1, "apply reuses the collected manifest");
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt154_d548_deferred_busy_retains_attempts_and_applies_without_extra_call() {
        if !bt154_spawn_us_child(
            "bt154_d548_deferred_busy_retains_attempts_and_applies_without_extra_call",
        ) {
            return;
        }
        let root_dir = root("bt154-us-d-deferred-a2");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        crate::provider_bad_rows::tests::initialize(&root);
        let catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let hook = std::sync::Arc::new(Bt154CampaignHook {
            root: root.clone(),
            armed: std::sync::atomic::AtomicBool::new(false),
            lease: std::sync::Mutex::new(None),
        });
        let (url, seen, server) =
            bt154_mock_ls_with_campaign_hook(rows.clone(), hook.clone()).await;
        let engine = bt154_engine(&root, &url);
        let l = leg(0);
        let mut st = state();
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(true)
        );
        *rows.lock().unwrap() = vec![bt154_row("20260904", 99.0)];
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(false)
        );
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let calls_before = seen.lock().unwrap().len();
        let t0 = DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        hook.armed.store(true, std::sync::atomic::Ordering::SeqCst);
        let task_engine = engine.clone();
        let handle = tokio::spawn(async move {
            crate::candle_store::basis_reimport::process_once_at(&task_engine, t0).await
        });
        // A real campaign enters while the U10 collect request is in flight.
        // Collect finishes; the apply window waits for drain without consuming
        // the attempt or touching the stored candles.
        tokio::time::timeout(StdDuration::from_secs(5), async {
            loop {
                if crate::candle_store::collection_gate::auto_maintenance_snapshot(&root).is_some() {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("pending maintenance request observed");
        assert!(hook.lease.lock().unwrap().is_some(), "campaign lease must be held");
        assert_eq!(seen.lock().unwrap().len(), calls_before + 1);
        let q = bt154_queue_json(&root);
        let item = &q["items"]["us:us:C00:D"];
        assert_eq!(item["attempts"], 0);
        assert_eq!(item["state"], "queued");
        assert_eq!(item["reserved_calls"], 0);
        assert!(item["run_id"].as_str().is_some());
        let snapshot = crate::candle_store::collection_gate::auto_maintenance_snapshot(&root).unwrap();
        assert_eq!((snapshot.targets, snapshot.applying), (1, false));
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );
        // Release the campaign within the wait bound: the same manifest is
        // applied with no extra provider call and no consumed attempt.
        drop(hook.lease.lock().unwrap().take());
        let processed = tokio::time::timeout(StdDuration::from_secs(5), handle)
            .await
            .expect("pending window completed after campaign release")
            .unwrap()
            .unwrap();
        assert_eq!(processed, 1);
        assert_eq!(
            seen.lock().unwrap().len(),
            calls_before + 1,
            "deferred apply must reuse the collected manifest without another LS call"
        );
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        assert!(bt154_queue_json(&root)["items"].as_object().unwrap().is_empty());
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_window_timeout_defers_then_reuses_manifest_without_extra_call() {
        if !bt154_spawn_us_child("bt165_window_timeout_defers_then_reuses_manifest_without_extra_call") {
            return;
        }
        let root_dir = root("bt165-us-d-timeout");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, rows, seen, server) = bt154_seed_us_daily_mismatch(&root, "timeout").await;
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        let calls_before = seen.lock().unwrap().len();
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        let t0 = DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at_with_drain_wait(
                &engine,
                t0,
                StdDuration::from_millis(40)
            )
            .await
            .unwrap(),
            0
        );
        assert!(crate::candle_store::collection_gate::auto_maintenance_snapshot(&root).is_none());
        let q = bt154_queue_json(&root);
        let item = &q["items"]["us:us:C00:D"];
        assert_eq!(item["attempts"], 0);
        assert_eq!(item["state"], "queued");
        assert_eq!(item["reserved_calls"], 0);
        assert_eq!(item["defer_reason"], "regular_collection_busy");
        assert!(item["run_id"].as_str().is_some());
        assert_eq!(seen.lock().unwrap().len(), calls_before + 1);
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );
        drop(campaign);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(
                &engine,
                t0 + chrono::Duration::seconds(1)
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(seen.lock().unwrap().len(), calls_before + 1, "no extra LS call after timeout");
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_prepared_batch_opens_one_window_after_drain_blackout_and_status() {
        if !bt154_spawn_us_child(
            "bt165_prepared_batch_opens_one_window_after_drain_blackout_and_status",
        ) {
            return;
        }
        use crate::candle_store::collection_gate as gate;
        let root_dir = root("bt165-us-d-batch");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C01"]);
        crate::provider_bad_rows::tests::initialize(&root);
        let catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true},{"symbol":"C01","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(&root, &url);
        let l0 = leg(0);
        let l1 = leg(1);
        let mut st = state();
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l0).await, Disposition::Settled(true));
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l1).await, Disposition::Settled(true));
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l0).await, Disposition::Settled(false));
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l1).await, Disposition::Settled(false));
        let seeded_calls = seen.lock().unwrap().len();
        gate::reset_auto_maintenance_request_count(&root);

        // Blackout 19:30 KST: two 30-second ticks collect and prepare both items
        // outside maintenance, but neither opens a window.
        let blackout = DateTime::parse_from_rfc3339("2026-12-16T10:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, blackout)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(
                &engine,
                blackout + chrono::Duration::seconds(1)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(&root), 0);
        assert_eq!(seen.lock().unwrap().len(), seeded_calls + 2);
        let status = crate::candle_store::basis_reimport::maintenance_status_at(
            &root,
            blackout + chrono::Duration::seconds(1),
        );
        assert_eq!(status["phase"], "deferred");
        assert_eq!(status["reason"], "auto_basis_reimport");
        assert_eq!(status["targets"], 2);
        assert_eq!(
            DateTime::parse_from_rfc3339(status["next_window_at"].as_str().unwrap())
                .unwrap()
                .with_timezone(&Utc),
            DateTime::parse_from_rfc3339("2026-12-16T12:00:00Z")
                .unwrap()
                .with_timezone(&Utc)
        );
        let q = bt154_queue_json(&root);
        for key in ["us:us:C00:D", "us:us:C01:D"] {
            assert_eq!(q["items"][key]["attempts"], 0);
            assert_eq!(q["items"][key]["state"], "queued");
            assert!(q["items"][key]["run_id"].as_str().is_some());
            assert_eq!(q["items"][key]["defer_reason"], "regular_collection_busy");
        }

        // 21:00 KST window: one drain for both prepared items; new admissions are
        // refused while waiting; release lets the single window apply both.
        let allowed = DateTime::parse_from_rfc3339("2026-12-16T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let worker_spy = crate::backfill_util::test_watch_worker_starts(&root);
        let campaign = gate::us_campaign(&root, None).unwrap();
        let task_engine = engine.clone();
        let handle = tokio::spawn(async move {
            crate::candle_store::basis_reimport::process_once_at(&task_engine, allowed).await
        });
        tokio::time::timeout(StdDuration::from_secs(5), async {
            loop {
                if gate::auto_maintenance_snapshot(&root).is_some() {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("prepared batch requested maintenance");
        let snapshot = gate::auto_maintenance_snapshot(&root).unwrap();
        assert!(!snapshot.applying);
        assert_eq!(snapshot.targets, 2);
        assert!(gate::writer(&root).is_err());
        assert!(gate::collector(&root).is_err());
        assert!(gate::us_campaign(&root, None).is_err());
        assert!(gate::try_enter(&root, "D", 1, 1).is_none());
        let control = gate::control(&root, "status").unwrap();
        let exposed = &control["auto_basis_reimport_maintenance"];
        assert_eq!(exposed["phase"], "waiting");
        assert_eq!(exposed["reason"], "auto_basis_reimport");
        assert_eq!(exposed["targets"], 2);
        assert!(exposed["since"].as_str().is_some());
        drop(campaign);
        let processed = tokio::time::timeout(StdDuration::from_secs(5), handle)
            .await
            .expect("single maintenance window completed")
            .unwrap()
            .unwrap();
        assert_eq!(processed, 2, "both prepared items applied in one window");
        assert_eq!(gate::auto_maintenance_request_count(&root), 1, "one drain window for the batch");
        assert_eq!(
            worker_spy.snapshot().get("auto_maintenance_release").copied().unwrap_or(0),
            1,
            "window release reconnects automatic collection resume paths"
        );
        assert_eq!(seen.lock().unwrap().len(), seeded_calls + 2, "apply reused manifests");
        for symbol in ["C00", "C01"] {
            let path = Path::new(&root).join(format!("candle-store/us/D/{symbol}.csv"));
            assert_eq!(
                crate::candle_csv::read(&path)
                    .unwrap()
                    .iter()
                    .map(|r| r.candle.close)
                    .collect::<Vec<_>>(),
                vec![99.0, 99.0]
            );
        }
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        assert!(bt154_queue_json(&root)["items"].as_object().unwrap().is_empty());
        let q = bt154_queue_json(&root);
        assert_eq!(
            DateTime::parse_from_rfc3339(q["last_maintenance_window_at"].as_str().unwrap())
                .unwrap()
                .with_timezone(&Utc),
            allowed
        );
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_flat_multi_item_queue_collects_all_before_one_window() {
        if !bt154_spawn_us_child("bt165_flat_multi_item_queue_collects_all_before_one_window") {
            return;
        }
        use crate::candle_store::collection_gate as gate;
        let root_dir = root("bt165-us-d-flat-batch");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00", "C01"]);
        crate::provider_bad_rows::tests::initialize(&root);
        let catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true},{"symbol":"C01","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 100.0),
            bt154_row("20260904", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(&root, &url);
        let l0 = leg(0);
        let l1 = leg(1);
        let mut st = state();
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l0).await, Disposition::Settled(true));
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l1).await, Disposition::Settled(true));
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l0).await, Disposition::Settled(false));
        assert_eq!(bt154_run_production(&root, &engine, &mut st, &l1).await, Disposition::Settled(false));
        let seeded_calls = seen.lock().unwrap().len();
        gate::reset_auto_maintenance_request_count(&root);
        let now = DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, now)
                .await
                .unwrap(),
            2,
            "both flat-queued items are collected then applied together"
        );
        assert_eq!(gate::auto_maintenance_request_count(&root), 1, "one drain window");
        assert_eq!(seen.lock().unwrap().len(), seeded_calls + 2, "two collections, no extra apply calls");
        for symbol in ["C00", "C01"] {
            let path = Path::new(&root).join(format!("candle-store/us/D/{symbol}.csv"));
            assert_eq!(
                crate::candle_csv::read(&path)
                    .unwrap()
                    .iter()
                    .map(|r| r.candle.close)
                    .collect::<Vec<_>>(),
                vec![99.0, 99.0]
            );
        }
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        let q = bt154_queue_json(&root);
        assert!(q["items"].as_object().unwrap().is_empty());
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_empty_episode_id_preserves_prepared_run_id_on_apply() {
        if !bt154_spawn_us_child("bt165_empty_episode_id_preserves_prepared_run_id_on_apply") {
            return;
        }
        let root_dir = root("bt165-us-d-empty-episode");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, rows, _seen, server) = bt154_seed_us_daily_mismatch(&root, "empty-episode").await;
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let blackout = DateTime::parse_from_rfc3339("2026-12-16T10:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, blackout)
                .await
                .unwrap(),
            0,
            "blackout collects and prepares without opening a window"
        );
        let queue_path = Path::new(&root).join("candle-ingestion/basis-reimport/queue.json");
        let mut q = bt154_queue_json(&root);
        assert!(q["items"]["us:us:C00:D"]["run_id"].as_str().is_some());
        q["items"]["us:us:C00:D"]["episode_id"] = serde_json::json!("");
        std::fs::write(&queue_path, serde_json::to_string_pretty(&q).unwrap()).unwrap();
        let allowed = DateTime::parse_from_rfc3339("2026-12-16T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, allowed)
                .await
                .unwrap(),
            1
        );
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt154_d548_same_coordinate_second_detection_gets_new_run_and_replaces_again() {
        if !bt154_spawn_us_child("bt154_d548_same_coordinate_second_detection_gets_new_run_and_replaces_again") {
            return;
        }
        let root_dir = root("bt154-us-d-second");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (engine, rows, _seen, server, _st, _l) =
            bt154_seed_us_daily_mismatch_with_state(&root, "second").await;
        let path = Path::new(&root).join("candle-store/us/D/C00.csv");
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ];
        let first_window = DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, first_window)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        let parent = crate::candle_store::kis_reimport::operator::parent(Path::new(&root)).unwrap();
        let mut first_runs: Vec<String> = std::fs::read_dir(&parent)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        first_runs.sort();
        assert_eq!(first_runs.len(), 1, "{first_runs:?}");

        // New basis change on the same coordinate (98) is a fresh episode.
        let l2 = leg(0);
        let mut st2 = state();
        *rows.lock().unwrap() = vec![bt154_row("20260904", 98.0)];
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st2, &l2).await,
            Disposition::Settled(false)
        );
        let q = bt154_queue_json(&root);
        assert_eq!(q["items"]["us:us:C00:D"]["state"], "queued");
        assert!(!q["items"]["us:us:C00:D"]["episode_id"].as_str().unwrap_or("").is_empty());
        *rows.lock().unwrap() = vec![
            bt154_row("20260903", 98.0),
            bt154_row("20260904", 98.0),
        ];
        let second_window = first_window
            + chrono::Duration::seconds(
                crate::candle_store::basis_reimport::MAINTENANCE_WINDOW_MIN_INTERVAL_SECS + 1,
            );
        assert_eq!(
            crate::candle_store::basis_reimport::process_once_at(&engine, second_window)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|r| r.candle.close)
                .collect::<Vec<_>>(),
            vec![98.0, 98.0],
            "second episode must replace again with a fresh U10 run"
        );
        assert!(crate::basis_change::load_active_changes(&root).is_empty());
        let mut all_runs: Vec<String> = std::fs::read_dir(&parent)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        all_runs.sort();
        assert_eq!(all_runs.len(), 2, "{all_runs:?}");
        assert_ne!(all_runs[0], all_runs[1]);
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt154_d549_us_monthly_overlap_scale_change_is_basis_mismatch_hold() {
        let root_dir = root("bt154-us-m");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260731", 100.0),
            bt154_row("20260831", 100.0),
        ]));
        let (url, seen, server) = bt154_mock_ls(rows.clone()).await;
        let engine = bt154_engine(&root, &url);
        let mut l = leg(0);
        l.period = "M".into();
        l.target_date = "2026-09-30".into();
        l.bucket_id = "2026-09".into();
        l.completion = Some(
            crate::candle_store::period_completion::PeriodCompletion::for_range(
                NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(),
                "M",
            )
            .unwrap(),
        );
        let mut st = state();
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(true)
        );
        let path = Path::new(&root).join("candle-store/us/M/C00.csv");
        let before = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            before.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![100.0, 100.0]
        );

        // 월봉도 겹친 닫힌 버킷(07·08)이 새 배율(50)로 소급 변경된다.
        *rows.lock().unwrap() = vec![
            bt154_row("20260731", 50.0),
            bt154_row("20260831", 50.0),
            bt154_row("20260930", 50.0),
        ];
        // D549: 미장 W/M/Y 는 자동 전체 재요청·자동 교체 없이 닫힌 버킷
        // 가격 차이를 basis_mismatch 로 보류하고 #150 목록에 남긴다.
        assert_eq!(
            bt154_run_production(&root, &engine, &mut st, &l).await,
            Disposition::Settled(false)
        );
        let after = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            after.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![100.0, 100.0],
            "W/M/Y basis mismatch must not replace stored history"
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            2,
            "initial fetch + short refresh only, no automatic full refetch"
        );
        let item = &st.isolated[&key(&l)];
        assert_eq!(item.state.last_error_class, "basis_mismatch");
        let active = crate::basis_change::load_active_changes(&root);
        assert_eq!(active.len(), 1, "{active:?}");
        assert_eq!(active[0].period, "M");
        assert_eq!(active[0].auto_reimport, None, "W/M/Y must not enter the automatic queue");
        assert!(crate::candle_store::basis_reimport::status_snapshot(&root).is_empty());
        server.abort();
        let _ = server.await;
    }
}

#[cfg(test)]
#[path = "us_candle_update/c0_tests.rs"]
mod c0_tests;

#[cfg(test)]
#[path = "us_candle_update/tests/b33b_s2c.rs"]
mod b33b_s2c_tests;

#[cfg(test)]
#[path = "us_candle_store/cal0k_tests.rs"]
mod cal0k_tests;
#[cfg(test)]
mod bt156_tests {
    use super::tests::{bt154_mock_ls, bt154_row};
    use chrono::{NaiveDate, Utc};
    use std::path::Path;

    #[tokio::test]
    async fn bt154_u10_by_id_d_collect_and_apply_uses_physical_by_id_path() {
        use crate::candle_store::kis_reimport::{Coordinate, RunSpec};
        let base = crate::test_temp::TestTempDir::new("bt154-u10-byid");
        let root_path = base.join("core");
        std::fs::create_dir_all(&root_path).unwrap();
        let root = root_path.to_str().unwrap().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        crate::collection_targets::test_admit(&root, &[], &["C00"]);
        let catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(
            &catalog,
            r#"[{"symbol":"C00","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
        )
        .unwrap();
        let observed = crate::us_ticker_identity::coords::register_or_observe_symbol(
            &root,
            "C00",
            "NAS",
            Some("0000000001"),
            None,
            None,
            Utc::now(),
        )
        .unwrap();
        let key = observed.security_key().clone();
        let rel = format!("candle-store/us/by-id/D/{}.csv", key.as_str());
        let by_id_path = Path::new(&root).join(&rel);
        std::fs::create_dir_all(by_id_path.parent().unwrap()).unwrap();
        let old = format!(
            "{},100,100,100,100,10\n{},100,100,100,100,10\n",
            bt154_row("20260903", 100.0)["date"]
                .as_str()
                .map(|_| NaiveDate::from_ymd_opt(2026, 9, 3).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp())
                .unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 4).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp(),
        );
        std::fs::write(&by_id_path, &old).unwrap();
        let rows = std::sync::Arc::new(std::sync::Mutex::new(vec![
            bt154_row("20260903", 99.0),
            bt154_row("20260904", 99.0),
        ]));
        let (url, _seen, server) = bt154_mock_ls(rows).await;
        let ls = crate::ls_rest::LsAuth::test_fixture_at(&url);
        let staging = base.join("kis-reimport");
        std::fs::create_dir_all(&staging).unwrap();
        let raw_coordinate = Coordinate {
            venue: "us".into(),
            period: "D".into(),
            code: "C00".into(),
            start: "20260901".into(),
            target: "20260904".into(),
            path: None,
        };
        // Screen/Go requests carry no path. The server resolves by-id from
        // (venue, code, period, range) and rejects unsafe or mismatched paths.
        let resolved = crate::candle_store::kis_reimport::operator::resolve_requested_coordinate(
            &root,
            raw_coordinate.clone(),
            Utc::now(),
        )
        .unwrap();
        assert_eq!(resolved.path.as_deref(), Some(rel.as_str()));
        let one_min = crate::candle_store::kis_reimport::resolve_coordinate_path(
            &root, "us", "1m", "C00", "20260901", "20260904", None,
        )
        .unwrap();
        assert_eq!(one_min, format!("candle-store/us/by-id/1m/{}.csv", key.as_str()));
        let mut raw_one_min = raw_coordinate.clone();
        raw_one_min.period = "1m".into();
        let resolved_one_min =
            crate::candle_store::kis_reimport::operator::resolve_requested_coordinate(
                &root,
                raw_one_min,
                Utc::now(),
            )
            .unwrap();
        assert_eq!(resolved_one_min.path.as_deref(), Some(one_min.as_str()));
        for bad in [
            "/etc/passwd".to_string(),
            format!("candle-store/us/by-id/D/../D/{}.csv", key.as_str()),
            "candle-store/us/D/C01.csv".to_string(),
        ] {
            let mut coordinate = raw_coordinate.clone();
            coordinate.path = Some(bad);
            assert!(
                crate::candle_store::kis_reimport::operator::resolve_requested_coordinate(
                    &root,
                    coordinate,
                    Utc::now(),
                )
                .is_err(),
                "unsafe or mismatched request path must be rejected"
            );
        }
        let spec = RunSpec {
            run_id: "byid-u10-d".into(),
            code_version: "bt154-test".into(),
            coordinates: vec![resolved],
            row_exception_approval: None,
            badrow_policy: None,
        };
        let manifest = crate::candle_store::kis_reimport::collect_with_ls(
            &staging,
            Path::new(&root),
            "http://127.0.0.1:1",
            &spec,
            Some(&ls),
        )
        .await
        .unwrap();
        let candidate = &manifest.candidates[0];
        assert!(
            candidate.comparison.eligible,
            "{:?} {:?}",
            candidate.comparison.reasons,
            candidate.failure_detail
        );
        assert_eq!(candidate.coordinate.path(), rel);
        // Automatic apply shares the same maintenance exclusion as manual U10.
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        let error = crate::candle_store::kis_reimport::operator::auto_apply(
            &root,
            "byid-u10-d",
            &spec,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), "reimport_writer_busy");
        assert_eq!(crate::candle_csv::read(&by_id_path).unwrap().iter().map(|r| r.candle.close).collect::<Vec<_>>(), vec![100.0, 100.0]);
        drop(campaign);
        let receipt = crate::candle_store::kis_reimport::apply_coordinate(
            &staging,
            Path::new(&root),
            &spec,
            0,
        )
        .await
        .unwrap();
        assert_eq!(receipt.projection, "applied", "{:?}", receipt.error);
        assert_eq!(
            std::fs::read(staging.join("byid-u10-d/applications/0/canonical.csv")).unwrap(),
            old.as_bytes()
        );
        let after = crate::candle_csv::read(&by_id_path).unwrap();
        assert_eq!(
            after.iter().map(|r| r.candle.close).collect::<Vec<_>>(),
            vec![99.0, 99.0]
        );
        assert!(!Path::new(&root).join("candle-store/us/D/C00.csv").exists());
        server.abort();
        let _ = server.await;
    }

}
