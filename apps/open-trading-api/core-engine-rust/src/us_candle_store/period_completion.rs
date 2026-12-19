//! Requested US period ranges; UTC midnight labels are dates, never ET instants.
use super::*;
use crate::candle_csv::Row;
use crate::candle_store::period_completion::{
    bucket, bucket_membership, candle_date_in_range, candles_hash, gap_only_buckets,
    PeriodCompletion, PeriodExhaustion,
};
use std::collections::BTreeSet;

fn coord(leg: &UpdateLeg) -> String {
    format!("{}:{}", leg.symbol.symbol, leg.period)
}
fn rows(root: &str, leg: &UpdateLeg) -> Vec<Candle> {
    read_range(root, &leg.period, &leg.symbol.symbol, None, None)
}
/// `us_candle_store.rs` 의 기존 호출 이름을 유지하는 얇은 별칭 — 계산은 공용
/// `candle_store::period_completion::bucket_membership` 한 곳이다.
pub(super) fn membership(rows: &[Candle], period: &str) -> BTreeSet<String> {
    bucket_membership(rows, period)
}
fn date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(raw, "%Y%m%d"))
        .ok()
}

pub(super) fn plan(
    root: &str,
    universe: &UpdatePlan,
    st: &mut UsUpdateState,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    let timer = std::time::Instant::now();
    st.frozen_legs
        .retain(|leg| !matches!(leg.period.as_str(), "W" | "M" | "Y"));
    // D ahead of minutes and every period leg, independent of hot/cold tier.
    st.frozen_legs.sort_by_key(|leg| leg.period != "D");
    let target = if st.target_date.is_empty() {
        now.with_timezone(&chrono_tz::America::New_York).date_naive()
    } else {
        date(&st.target_date).context("invalid period request date")?
    };
    let mut reads = 0usize;
    let mut symbols = BTreeSet::new();
    let default_floor = date(DAILY_FLOOR_DATE).expect("history floor");
    for symbol in universe.hot.iter().chain(&universe.boundary_cold) {
        if !symbols.insert(symbol.symbol.clone()) {
            continue;
        }
        for tf in ["W", "M", "Y"] {
            reads += 1;
            let path = collection_csv_path(
                root,
                tf,
                &symbol.symbol,
                symbol.security_key.as_deref(),
                default_floor,
                target,
            );
            let mut floor = default_floor;
            if let Some(path) = path.as_ref() {
                let coordinate = crate::candle_wal::coordinate(root, path)?;
                let receiving =
                    match crate::candle_store::period_reset::receiving(root, &coordinate) {
                        Ok(receiving) => receiving,
                        Err(error) => {
                            tracing::warn!(
                                %coordinate,
                                %error,
                                "US period plan keeps full floor for reset coordinate"
                            );
                            true
                        }
                    };
                if !receiving {
                    floor = crate::candle_store::period_completion::csv_boundary_dates(path)
                        .map(|(first, _)| first)
                        .unwrap_or(default_floor);
                }
            }
            let timeframe = crate::candle_expectations::Timeframe::parse(tf)?;
            st.frozen_legs.push(UpdateLeg {
                symbol: symbol.clone(),
                period: tf.into(),
                security_key: symbol.security_key.clone(),
                tier: UpdateTier::BoundaryCold,
                daily_back_days: 0,
                target_date: target.to_string(),
                bucket_id: timeframe.label(target),
                // Keep old manifest fields without inferring market-day sets.
                completion: Some(PeriodCompletion::for_range(floor, target, tf)?),
            });
        }
    }
    tracing::info!(
        event = "us_period_plan",
        symbols = symbols.len(),
        csv_reads = reads,
        elapsed_us = timer.elapsed().as_micros() as u64,
        legs = st.frozen_legs.len()
    );
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub(crate) static RECORD_EXHAUSTED_ROWS_READS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

pub(super) fn record_exhausted(root: &str, st: &mut UsUpdateState) {
    for item in st.isolated.values() {
        let Some(plan) = &item.leg.completion else {
            continue;
        };
        let key = coord(&item.leg);
        if item.state.coverage_state.is_complete() {
            st.period_exhausted.remove(&key);
            continue;
        }
        // CALREPLAY Busy settles only this execution slice, not provider recovery.
        // Its persisted backoff must survive even after multiple LS/KIS attempts.
        if item.state.last_error_class == "generation_busy"
            || item.state.execution_state != crate::candle_store::UpdateExecutionState::Settled
        {
            continue;
        }
        if st
            .period_exhausted
            .get(&key)
            .is_some_and(|old| old.campaign_id == item.state.campaign_id)
            && item.state.manual_retry_id.is_none()
        {
            continue;
        }
        // An empty plan can never lose a bucket to disk contents, so the stored rows
        // cannot change the outcome: only a stale record after two LS attempts is
        // dropped (same as the old read path), everything else is left untouched.
        if plan.missing.is_empty() {
            if item.state.ls_attempts >= 2 {
                st.period_exhausted.remove(&key);
            }
            continue;
        }
        // In-memory filters first: disk reads below are O(rows) per item.
        let could_be_gap_only = matches!(
            item.state.coverage_state,
            crate::candle_store::UpdateCoverageState::ProviderGapUnhandled
                | crate::candle_store::UpdateCoverageState::ProviderGapExcluded
        ) && !item.state.provider_bad_rows.is_empty();
        if item.state.ls_attempts < 2 && !could_be_gap_only {
            continue;
        }
        let eligible_for_insert = could_be_gap_only
            || (item.state.ls_attempts >= 2
                && (item.state.coverage_state
                    == crate::candle_store::UpdateCoverageState::FallbackUnsupported
                    || item.state.kis_attempts >= 1
                    || item.leg.period == "Y"
                    || item.state.last_error_class == "recovery_conflict"));
        if !eligible_for_insert && !st.period_exhausted.contains_key(&key) {
            continue;
        }
        #[cfg(test)]
        RECORD_EXHAUSTED_ROWS_READS.with(|c| c.set(c.get() + 1));
        let stored = rows(root, &item.leg);
        let missing: BTreeSet<_> = plan
            .missing
            .difference(&membership(&stored, &item.leg.period))
            .cloned()
            .collect();
        let gap_only = if could_be_gap_only {
            let known = crate::provider_bad_rows::ingestion::buckets_for_items(
                root,
                &item.state.provider_bad_rows,
            )
            .unwrap_or_default();
            gap_only_buckets(item.state.coverage_state, &missing, &known)
        } else {
            false
        };
        if item.state.ls_attempts < 2 && !gap_only {
            continue;
        }
        if missing.is_empty() {
            st.period_exhausted.remove(&key);
        } else if gap_only
            || (item.state.ls_attempts >= 2
                && (item.state.coverage_state
                    == crate::candle_store::UpdateCoverageState::FallbackUnsupported
                    || item.state.kis_attempts >= 1
                    || item.leg.period == "Y"
                    || item.state.last_error_class == "recovery_conflict"))
        {
            st.period_exhausted.insert(
                key,
                PeriodExhaustion::build_exhaustion(
                    candles_hash(&stored),
                    plan.allowed.clone(),
                    missing,
                    item.state.campaign_id.clone(),
                    if gap_only {
                        if item.state.coverage_state
                            == crate::candle_store::UpdateCoverageState::ProviderGapExcluded
                        {
                            "provider_row_excluded"
                        } else {
                            "provider_row_pending"
                        }
                        .into()
                    } else {
                        item.state.last_error_class.clone()
                    },
                ),
            );
        }
    }
}

pub(super) fn complete(
    root: &str,
    symbol: &str,
    security_key: Option<&str>,
    period: &str,
    plan: &PeriodCompletion,
) -> Result<Vec<String>> {
    let range = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d");
    let path = collection_csv_path(root, period, symbol, security_key, range(&plan.start)?, range(&plan.end)?)
        .ok_or_else(|| anyhow::anyhow!("us_by_id_coordinate_unresolved: {symbol}/{period}"))?;
    let has_gaps = if crate::provider_bad_rows::path(root).try_exists()? {
        let gaps = provider_gaps_in_range(root, symbol, period, &plan.start, &plan.end)?;
        gaps.unhandled + gaps.excluded > 0
    } else { false };
    let stored = crate::candle_csv::read(&path)?;
    let in_range = |row: &&crate::candle_csv::Row| {
        candle_date_in_range(&row.candle, &plan.start, &plan.end)
    };
    anyhow::ensure!(stored.iter().find(in_range).is_some() || has_gaps,
        "ls_no_data_without_proof: no stored period rows in requested range");
    let proofs: BTreeSet<_> = stored
        .iter()
        .filter(in_range)
        .filter(|r| !r.proof_id.is_empty())
        .map(|r| r.proof_id.clone())
        .collect();
    Ok(proofs.into_iter().collect())
}

/// Revalidate a stored W/M/Y completion from the canonical `by-id` CSV without
/// contacting a provider. Any unresolved bad-row gap keeps the coordinate
/// isolated; rows must cover the requested range and every planned missing bucket.
pub(super) fn verify_stored_complete(root: &str, leg: &UpdateLeg) -> Result<Vec<String>> {
    anyhow::ensure!(
        matches!(leg.period.as_str(), "W" | "M" | "Y"),
        "us_period_reconcile_not_period: {}",
        leg.period
    );
    let plan = leg
        .completion
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("us_period_reconcile_no_completion"))?;
    let range = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d");
    let path = collection_csv_path(
        root,
        &leg.period,
        &leg.symbol.symbol,
        leg.security_key.as_deref(),
        range(&plan.start)?,
        range(&plan.end)?,
    )
    .ok_or_else(|| {
        anyhow::anyhow!(
            "us_by_id_coordinate_unresolved: {}/{}",
            leg.symbol.symbol,
            leg.period
        )
    })?;
    if crate::provider_bad_rows::path(root).try_exists()? {
        let gaps =
            provider_gaps_in_range(root, &leg.symbol.symbol, &leg.period, &plan.start, &plan.end)?;
        anyhow::ensure!(
            gaps.unhandled + gaps.excluded == 0,
            "provider_bad_rows_pending: {}/{} unhandled={} excluded={}",
            leg.symbol.symbol,
            leg.period,
            gaps.unhandled,
            gaps.excluded
        );
    }
    let stored = crate::candle_csv::read(&path)?;
    let in_range =
        |row: &crate::candle_csv::Row| candle_date_in_range(&row.candle, &plan.start, &plan.end);
    anyhow::ensure!(
        stored.iter().any(in_range),
        "ls_no_data_without_proof: no stored period rows in requested range"
    );
    if !plan.missing.is_empty() {
        let candles: Vec<Candle> = stored.iter().map(|row| row.candle.clone()).collect();
        let stored_buckets = membership(&candles, &leg.period);
        anyhow::ensure!(
            plan.missing.is_subset(&stored_buckets),
            "period_completion_missing_buckets: {}/{}",
            leg.symbol.symbol,
            leg.period
        );
    }
    let proofs: BTreeSet<_> = stored
        .iter()
        .filter(|row| in_range(row))
        .filter(|row| !row.proof_id.is_empty())
        .map(|row| row.proof_id.clone())
        .collect();
    Ok(proofs.into_iter().collect())
}

// D548/D549: closed logical buckets use the shared overlap comparator and the
// same proof-response settlement boundary as D. Stored or incoming rows whose
// proof was captured before the bucket settlement instant never trigger a hold;
// forming rows remain healable after the bucket closes.
pub(super) fn mismatch_rows(
    root: &str,
    existing: &[Row],
    incoming: &[Row],
    period: &str,
) -> Result<Option<(String, f64, f64)>> {
    let usable = |row: &Row| {
        row.source == "ls"
            && row.price_basis == "adjusted"
            && !row.proof_id.is_empty()
    };
    let mut cache = BTreeMap::new();
    let mut old: BTreeMap<String, f64> = BTreeMap::new();
    for row in existing.iter().filter(|row| usable(row)) {
        if !crate::candle_wal::us_row_settled(root, row, period, &mut cache)? {
            continue;
        }
        if let Some(bucket) = bucket(&row.candle, period) {
            old.insert(bucket, row.candle.close);
        }
    }
    for row in incoming.iter().filter(|row| usable(row)) {
        if !crate::candle_wal::us_row_settled(root, row, period, &mut cache)? {
            continue;
        }
        let Some(bucket) = bucket(&row.candle, period) else { continue };
        if let Some(previous) = old.get(&bucket) {
            if crate::candle_wal::adjusted_price_overlap_differs(
                "candle-store/us/",
                period,
                *previous,
                row.candle.close,
            ) {
                return Ok(Some((bucket, *previous, row.candle.close)));
            }
        }
    }
    Ok(None)
}

pub(super) fn mismatch_error(detail: (String, f64, f64)) -> anyhow::Error {
    crate::basis_change::mismatch(
        "basis_mismatch: LS adjusted-price overlap close differs",
        Some(detail.0),
        Some(detail.1),
        Some(detail.2),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn collect(
    state: &EngineState,
    sym: &UsSymbol,
    period: &str,
    bucket_id: &str,
    target: &str,
    plan: &PeriodCompletion,
    budget: &mut RunBudget,
    max_attempts: Option<u8>,
    now: Option<i64>,
) -> Result<UpdatePeriodOutcome> {
    let planned_start = date(&plan.start).context("invalid US period plan start")?;
    let target_date = date(target)
        .or_else(|| date(&plan.end))
        .context("invalid US period target")?;
    let default_floor = date(DAILY_FLOOR_DATE).expect("history floor");
    let csv_path = collection_csv_path(
        &state.data_root,
        period,
        &sym.symbol,
        sym.security_key.as_deref(),
        planned_start,
        target_date,
    )
    .ok_or_else(|| {
        anyhow::anyhow!("us_by_id_coordinate_unresolved: {}/{}", sym.symbol, period)
    })?;
    let coordinate = crate::candle_wal::coordinate(&state.data_root, &csv_path)?;
    let window = crate::candle_store::period_completion::resolve_period_fetch_window(
        &state.data_root,
        &coordinate,
        &csv_path,
        period,
        planned_start,
        target_date,
        default_floor,
    )?;
    let first_date_before_write =
        crate::candle_store::period_completion::csv_boundary_dates(&csv_path)
            .map(|(first, _)| first);
    let mut effective_plan = PeriodCompletion::for_range(window.start, window.end, period)?;
    effective_plan.allowed = plan.allowed.clone();
    effective_plan.missing = plan.missing.clone();
    let (guard, meter) = leg_guard(period, budget.walk_call_limit());
    let fetched = fetch_daily(
        state,
        DailyFetchRequest {
            sym,
            period,
            sdate: &effective_plan.start.replace('-', ""),
            edate: &effective_plan.end.replace('-', ""),
            bucket_id,
            exact_target: target,
            max_pages: budget.page_limit(UPDATE_DAILY_MAX_PAGES),
            guard: Some(&guard),
            max_physical_attempts: max_attempts,
            weekend_now: now,
        },
    )
    .await;
    budget.spend_calls(meter.load(Ordering::Relaxed));
    let (fetch, _) = fetched?;
    let bars = to_store_candles(&fetch.candles);
    // write_period_keyed performs the proof-settled logical-bucket comparison
    // after attribution, so forming rows cannot become false basis mismatches
    // later while preserving the coordinate's security_key isolation.
    let write = write_period_keyed(
        &state.data_root,
        &sym.symbol,
        sym.security_key.as_deref(),
        Some(sym.exchange.as_str()),
        period,
        &bars,
        false,
    );
    let written = if bars.is_empty() || fetch.truncated {
        // Preserve partial rows without awarding the enclosing attempt a
        // collection-complete receipt that recovery could misread as success.
        crate::candle_wal::collection_scope(String::new(), write).await
    } else {
        write.await
    };
    let (stored_rows, written_coordinate) = match written {
        Ok(written) => written,
        Err(error) => {
            crate::candle_store::period_completion::invalidate_verified_on_basis_mismatch(
                &state.data_root,
                &coordinate,
                period,
                &error,
            );
            return Err(error);
        }
    };
    let provider_gaps = provider_gaps_in_range(
        &state.data_root,
        &sym.symbol,
        period,
        &effective_plan.start,
        &effective_plan.end,
    )?;
    anyhow::ensure!(!bars.is_empty() || provider_gaps.unhandled + provider_gaps.excluded > 0,
        "ls_no_data_without_proof: empty period response");
    // A capped walk keeps received rows, but does not claim provider completion.
    anyhow::ensure!(!fetch.truncated, "period_range_incomplete: provider walk truncated");
    let proof_ids = complete(
        &state.data_root,
        &sym.symbol,
        sym.security_key.as_deref(),
        period,
        &effective_plan,
    )?;
    if !bars.is_empty()
        && !fetch.truncated
        && !window.incremental
        && !proof_ids.is_empty()
        && provider_gaps.unhandled + provider_gaps.excluded == 0
    {
        let floor = if window.receiving {
            default_floor
        } else {
            first_date_before_write.unwrap_or(default_floor)
        };
        let expected_full_start = crate::candle_expectations::Timeframe::parse(period)?
            .bounds(floor.min(target_date))?
            .0;
        if window.start <= expected_full_start {
            let last_proof = proof_ids.last().map(String::as_str).unwrap_or("");
            let proof_sha = crate::candle_csv::sha(proof_ids.join(",").as_bytes());
            crate::candle_store::period_completion::record_verified(
                &state.data_root,
                &written_coordinate,
                period,
                &effective_plan.start.replace('-', ""),
                &effective_plan.end.replace('-', ""),
                last_proof,
                &proof_sha,
            )?;
        }
    }
    Ok(UpdatePeriodOutcome {
        provider_gaps,
        stored_rows,
        proof_ids,
        ..Default::default()
    })
}

#[cfg(test)]
pub(super) fn check_supplement(root: &str, leg: &UpdateLeg, incoming: &[Candle]) -> Result<()> {
    let stored = rows(root, leg);
    if !stored.is_empty() {
        let old = membership(&stored, &leg.period);
        anyhow::ensure!(
            incoming
                .iter()
                .any(|c| bucket(c, &leg.period).is_some_and(|b| old.contains(&b))),
            "recovery_conflict: KIS price basis overlap missing or changed"
        );
        let path = crate::us_candle_store::leg_collection_csv_path(root, leg)
            .context("supplement coordinate path unavailable")?;
        let old_rows = crate::candle_csv::read(&path)?;
        let synthetic: Vec<Row> = incoming
            .iter()
            .filter_map(|candle| {
                let key = bucket(candle, &leg.period)?;
                let template = old_rows.iter().find(|row| {
                    bucket(&row.candle, &leg.period).as_deref() == Some(key.as_str())
                        && row.source == "ls"
                        && row.price_basis == "adjusted"
                        && !row.proof_id.is_empty()
                })?;
                let mut row = template.clone();
                row.candle = *candle;
                row.seal();
                Some(row)
            })
            .collect();
        if let Some(detail) = mismatch_rows(root, &old_rows, &synthetic, &leg.period)? {
            return Err(mismatch_error(detail));
        }
    }
    Ok(())
}

/// Separate frozen period campaign, started only AFTER the D campaign settles.
/// Its checkpoint/budget never replaces the D cursor, denominator or retries.
/// A short slice yields to daily retry triggers; restart always dispatches D first.
const PERIOD_SLICE_MIN_SECONDS: u64 = 15;
const PERIOD_SLICE_MAX_SECONDS: u64 = 60;

/// A due daily retry yields only briefly; overdue retries previously clamped
/// the period slice deadline to zero and made every period start expire at once.
fn period_slice_seconds(daily: &UsUpdateState, now_ts: i64) -> u64 {
    let mut due = false;
    let mut future: Option<i64> = None;
    for retry in &daily.daily_retries {
        let Ok(at) = chrono::DateTime::parse_from_rfc3339(&retry.retry_at) else {
            continue;
        };
        let ts = at.timestamp();
        if ts <= now_ts {
            due = true;
        } else {
            future = Some(future.map_or(ts, |current| current.min(ts)));
        }
    }
    if due {
        return PERIOD_SLICE_MIN_SECONDS;
    }
    match future {
        Some(at) => (at - now_ts).clamp(
            PERIOD_SLICE_MIN_SECONDS as i64,
            PERIOD_SLICE_MAX_SECONDS as i64,
        ) as u64,
        None => PERIOD_SLICE_MAX_SECONDS,
    }
}

fn record_period_campaign_busy(state: &Arc<EngineState>, error: &str) -> Result<()> {
    let root = &state.data_root;
    let mut st = checked_update_state(root, true)?;
    st.period_only = true;
    let legs: Vec<UpdateLeg> = if st.frozen_work_ref.is_empty() {
        Vec::new()
    } else {
        crate::candle_due::thaw_work::<(UpdatePlan, Vec<UpdateLeg>)>(root, &st.frozen_work_ref)
            .map(|(_, legs)| legs)
            .unwrap_or_default()
    };
    let now = Utc::now().timestamp();
    let scheduled = record_daily_family_busy(&mut st, error, now, &legs);
    st.running = false;
    st.finished_at = Some(retry_rfc3339(now));
    if scheduled {
        st.resume_pending = true;
    } else {
        st.resume_pending = false;
    }
    super::parallel_update::sync_isolated_summary(&mut st);
    save_update_state(root, &st);
    Ok(())
}

pub(super) async fn run_campaign(state: &Arc<EngineState>, max_calls: u32) -> Result<()> {
    run_campaign_with_admission(state, max_calls, false).await
}

/// Daily-lane interleave path: a held parser is a fast deferral recorded in
/// the period checkpoint, never a blocking admission wait before D resumes.
pub(super) async fn run_campaign_yield(state: &Arc<EngineState>, max_calls: u32) -> Result<()> {
    run_campaign_with_admission(state, max_calls, true).await
}

async fn run_campaign_with_admission(
    state: &Arc<EngineState>,
    max_calls: u32,
    fail_fast_busy: bool,
) -> Result<()> {
    if shutdown_gate::automatic_collection_paused(&state.data_root)
        || shutdown_gate::is_shutting_down(&state.data_root)
    {
        return Ok(());
    }
    let result = run_campaign_inner(state, max_calls, fail_fast_busy).await;
    if let Err(error) = &result {
        if crate::candle_store::common_engine::is_generation_busy_error(error) {
            if let Err(record_error) =
                record_period_campaign_busy(state, &format!("{error:#}"))
            {
                tracing::warn!(
                    "us period campaign Busy backoff checkpoint unavailable: {record_error:#}"
                );
            }
        }
    }
    result
}

async fn run_campaign_inner(
    state: &Arc<EngineState>,
    max_calls: u32,
    fail_fast_busy: bool,
) -> Result<()> {
    let mut st = checked_update_state(&state.data_root, true)?;
    if st.stopped_because.starts_with("daily_family_busy_exhausted") {
        return Ok(());
    }
    let now = Utc::now();
    let now_ts = now.timestamp();
    if st.resume_pending
        && st
            .daily_family_busy_next_retry_at
            .as_deref()
            .is_some_and(|at| !retry_due_at(at, now_ts))
    {
        return Ok(());
    }
    let daily = checked_update_state(&state.data_root, false)?;
    let _permit = if fail_fast_busy {
        crate::series_ledger_store::runtime_write(&state.data_root)?
    } else {
        crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await?
    };
    drop(_permit);
    anyhow::ensure!(state.ls_auth.is_some(), "LS credentials absent");
    // Retire legacy collection entries once D has yielded. Corrupt legacy carry
    // data cannot block this independently frozen direct-provider campaign.
    if let Err(error) = crate::weekend_period_queue::WeekendPeriodQueue::open(&state.data_root) {
        tracing::warn!("legacy US period queue retirement unavailable: {error:#}");
    }
    st.period_only = true;
    st.stopped_because.clear();
    let resuming = st.resume_pending;
    let legs = if resuming {
        let (_, legs): (UpdatePlan, Vec<UpdateLeg>) =
            crate::candle_due::thaw_work(&state.data_root, &st.frozen_work_ref)?;
        let denominator = st
            .denominator
            .as_ref()
            .ok_or_else(|| anyhow!("period denominator missing"))?;
        anyhow::ensure!(
            denominator.coordinates_count == legs.len()
                && denominator.coordinates_hash
                    == crate::calendar_contract::hash(&serde_json::to_vec(&legs)?),
            "period manifest mismatch"
        );
        legs
    } else {
        // C3: 기간 완성 구성원 = 수집 대상 실효 집합(상한·회전 없음).
        let universe = target_universe(&state.data_root)?;
        let universe_plan = target_plan(universe.clone());
        st.campaign_id = format!("us-period-{}", now.timestamp_millis());
        st.target_date = now
            .with_timezone(&chrono_tz::America::New_York)
            .date_naive()
            .to_string();
        st.next_leg = 0;
        st.done = 0;
        st.errors = 0;
        st.regular_zero_scope_checked = true;
        st.boundary_plan = crate::candle_due::BoundaryPlan::default();
        plan(&state.data_root, &universe_plan, &mut st, now)?;
        // Freeze the requested coordinates and their actual query ranges.
        let legs = std::mem::take(&mut st.frozen_legs);
        st.denominator = Some(crate::candle_due::Denominator {
            frozen_at: now.to_rfc3339(),
            universe_hash: crate::calendar_contract::hash(&serde_json::to_vec(&universe)?),
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: crate::candle_due::listing_validity_hash(
                &state.data_root,
                "us",
            )?,
            coordinates_hash: crate::calendar_contract::hash(&serde_json::to_vec(&legs)?),
            coordinates_count: legs.len(),
        });
        st.frozen_work_ref =
            crate::candle_due::freeze_work(&state.data_root, &(&universe_plan, &legs))?;
        legs
    };
    st.running = true;
    st.resume_pending = true;
    st.execution_settled = false;
    st.coverage_complete = false;
    st.legs_total = legs.len();
    st.budget_max = max_calls;
    st.finished_at = None;
    super::preserve_campaign_started_at(&mut st, resuming, now);
    st.updated_at = now.to_rfc3339();
    // Yield before the next scheduled D retry, and at most once a minute. The
    // existing transport/walk deadline bounds a request already in flight.
    let seconds = period_slice_seconds(&daily, now_ts);
    st.rotation_window_seconds = seconds;
    crate::backfill_util::write_atomic(
        &native_update_path(&state.data_root, true),
        &serde_json::to_string(&st)?,
    )?;
    let mut executor = incremental::Production {
        state,
        regular_target: regular_daily_date(now.timestamp()),
        weekend_now: None,
    };
    let result = incremental::run(
        &state.data_root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(max_calls),
        &incremental::Policy::production(seconds),
    )
    .await;
    if result.is_ok() && clear_daily_family_busy(&mut st) {
        super::parallel_update::sync_isolated_summary(&mut st);
        save_update_state(&state.data_root, &st);
    }
    result
}

#[cfg(test)]
#[path = "cal0i_tests.rs"]
mod tests;
