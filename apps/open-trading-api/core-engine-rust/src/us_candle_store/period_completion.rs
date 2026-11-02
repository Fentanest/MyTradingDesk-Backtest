//! CAL-0i: direct-provider, regular-session closed buckets. Calendar work is
//! shared across the universe; UTC midnight labels are dates, never ET instants.
use super::*;
use crate::candle_store::period_completion::{bucket, PeriodCompletion, PeriodExhaustion};
use std::collections::BTreeSet;

fn coord(leg: &UpdateLeg) -> String {
    format!("{}:{}", leg.symbol.symbol, leg.period)
}
fn rows(root: &str, leg: &UpdateLeg) -> Vec<Candle> {
    read_range(root, &leg.period, &leg.symbol.symbol, None, None)
}
fn hash(rows: &[Candle]) -> String {
    crate::calendar_contract::hash(&serde_json::to_vec(rows).expect("candle encoding"))
}
pub(super) fn membership(rows: &[Candle], period: &str) -> BTreeSet<String> {
    rows.iter().filter_map(|c| bucket(c, period)).collect()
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
    let engine = crate::candle_expectations::ExpectationEngine::load(Path::new(root), 0)?;
    let today = now
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    for tf in ["W", "M", "Y"] {
        let outcome = engine.expected_periods(
            "regular",
            "regular",
            tf,
            crate::candle_expectations::DateRange {
                start: today,
                end: today,
                as_of: now,
            },
        )?;
        st.boundary_plan.decisions.insert(
            tf.into(),
            crate::candle_due::Decision::from_outcome(outcome),
        );
    }
    let Some(calendar_start) = engine.first_date("us", "regular") else {
        return Ok(());
    };
    let candidates: BTreeMap<_, _> = ["W", "M", "Y"]
        .into_iter()
        .map(|tf| {
            (
                tf,
                crate::candle_due::BoundaryPlan::completed_periods_with_engine(
                    &engine,
                    "regular",
                    "regular",
                    tf,
                    today,
                    (today - calendar_start).num_days().max(0),
                    now,
                ),
            )
        })
        .collect();
    for (tf, periods) in &candidates {
        if let Some(last) = periods.last() {
            let outcome = engine.expected_periods(
                "regular",
                "regular",
                tf,
                crate::candle_expectations::DateRange {
                    start: last.last_trading_date,
                    end: last.last_trading_date,
                    as_of: now,
                },
            )?;
            st.boundary_plan.decisions.insert(
                (*tf).into(),
                crate::candle_due::Decision::from_outcome(outcome),
            );
        }
    }
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?;
    let listing = owner.try_read_view()?.listing("us")?;
    let listing: BTreeMap<_, _> = listing
        .entries()
        .iter()
        .map(|e| (e.symbol.as_str(), &e.eligibility))
        .collect();
    let mut reads = 0usize;
    let mut symbols = BTreeSet::new();
    for symbol in universe.hot.iter().chain(&universe.boundary_cold) {
        if !symbols.insert(symbol.symbol.clone()) {
            continue;
        }
        let mut symbol_rows = BTreeMap::new();
        for tf in ["W", "M", "Y"] {
            reads += 1;
            symbol_rows.insert(tf, read_range(root, tf, &symbol.symbol, None, None));
        }
        let stored_floor = symbol_rows
            .values()
            .flatten()
            .filter_map(|c| chrono::DateTime::from_timestamp(c.ts, 0))
            .map(|at| at.date_naive())
            .min()
            .or_else(|| coverage(root, "D", &symbol.symbol).and_then(|(first, _)| date(&first)));
        let eligibility = listing.get(symbol.symbol.as_str());
        let n1_floor = eligibility.and_then(|e| {
            [
                e.listing_start_date.as_deref(),
                Some(e.eligibility_start_date.as_str()),
            ]
            .into_iter()
            .flatten()
            .filter_map(date)
            .max()
        });
        for tf in ["W", "M", "Y"] {
            let stored = &symbol_rows[tf];
            let own_floor = stored
                .first()
                .and_then(|c| chrono::DateTime::from_timestamp(c.ts, 0))
                .map(|at| at.date_naive());
            let Some(floor) = own_floor.or(stored_floor).or(n1_floor) else {
                continue;
            };
            let floor = n1_floor.map_or(floor, |n1| floor.max(n1));
            let timeframe = crate::candle_expectations::Timeframe::parse(tf)?;
            let ceiling = eligibility
                .and_then(|e| e.eligibility_end_date.as_deref())
                .and_then(date)
                .map(|d| timeframe.label(d));
            let periods: Vec<_> = candidates[tf]
                .iter()
                .filter(|p| {
                    p.label >= timeframe.label(floor)
                        && ceiling.as_ref().is_none_or(|end| &p.label <= end)
                })
                .collect();
            let Some(last) = periods.last() else {
                continue;
            };
            let present = membership(stored, tf);
            let allowed: BTreeSet<_> = periods.iter().map(|p| p.label.clone()).collect();
            let missing: BTreeSet<_> = allowed.difference(&present).cloned().collect();
            let key = format!("{}:{tf}", symbol.symbol);
            if missing.is_empty() {
                st.period_exhausted.remove(&key);
                continue;
            }
            if st.period_exhausted.get(&key).is_some_and(|old| {
                old.allowed == allowed
                    && old.missing == missing
                    && old.stored_hash.as_ref().is_none_or(|h| h == &hash(stored))
            }) {
                continue;
            }
            let overlap = periods.iter().rev().find(|p| present.contains(&p.label));
            let first = periods
                .iter()
                .find(|p| missing.contains(&p.label) || overlap.is_some_and(|o| o.label == p.label))
                .unwrap_or(last);
            let completion = PeriodCompletion {
                calendar_start: Some(calendar_start),
                start: timeframe.bounds(first.first_trading_date)?.0.to_string(),
                end: timeframe.bounds(last.last_trading_date)?.1.to_string(),
                allowed,
                missing,
            };
            st.frozen_legs.push(UpdateLeg {
                symbol: symbol.clone(),
                period: tf.into(),
                tier: UpdateTier::BoundaryCold,
                daily_back_days: 0,
                target_date: last.last_trading_date.to_string(),
                bucket_id: last.label.clone(),
                completion: Some(completion),
            });
        }
    }
    tracing::info!(
        event = "us_period_plan",
        symbols = symbols.len(),
        csv_reads = reads,
        calendar_loads = 1,
        elapsed_us = timer.elapsed().as_micros() as u64,
        legs = st.frozen_legs.len()
    );
    Ok(())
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
        let stored = rows(root, &item.leg);
        let missing: BTreeSet<_> = plan.missing.difference(&membership(&stored, &item.leg.period)).cloned().collect();
        let known=crate::provider_bad_rows::ingestion::buckets_for_items(root,&item.state.provider_bad_rows).unwrap_or_default();
        let gap_only=matches!(item.state.coverage_state,crate::candle_store::UpdateCoverageState::ProviderGapUnhandled|crate::candle_store::UpdateCoverageState::ProviderGapExcluded) && !missing.is_empty() && missing.is_subset(&known);
        if item.state.last_error_class == "generation_busy"
            || item.state.execution_state != crate::candle_store::UpdateExecutionState::Settled
            || (item.state.ls_attempts < 2 && !gap_only)
        {
            continue;
        }
        if st
            .period_exhausted
            .get(&key)
            .is_some_and(|old| old.campaign_id == item.state.campaign_id)
            && !item.state.coverage_state.is_complete()
            && item.state.manual_retry_id.is_none()
        {
            continue;
        }
        if item.state.coverage_state.is_complete() || missing.is_empty() {
            st.period_exhausted.remove(&key);
        } else if item.state.execution_state == crate::candle_store::UpdateExecutionState::Settled
            && (gap_only || (item.state.ls_attempts >= 2
            && (item.state.coverage_state
                == crate::candle_store::UpdateCoverageState::FallbackUnsupported
                || item.state.kis_attempts >= 1
                || item.leg.period == "Y"
                || item.state.last_error_class == "recovery_conflict")))
        {
            st.period_exhausted.insert(
                key,
                PeriodExhaustion {
                    stored_hash: Some(hash(&stored)),
                    allowed: plan.allowed.clone(),
                    missing,
                    campaign_id: item.state.campaign_id.clone(),
                    error_class: if gap_only {if item.state.coverage_state==crate::candle_store::UpdateCoverageState::ProviderGapExcluded {"provider_row_excluded"} else {"provider_row_pending"}.into()} else {item.state.last_error_class.clone()},
                },
            );
        }
    }
}

pub(super) fn complete(
    root: &str,
    symbol: &str,
    period: &str,
    plan: &PeriodCompletion,
) -> Result<Vec<String>> {
    let path = csv_path(root, period, symbol);
    let coord = crate::candle_wal::coordinate(root, &path)?;
    let gap_buckets=if crate::provider_bad_rows::path(root).try_exists()? {
        let gaps=crate::provider_bad_rows::ingestion::gaps(root,"us","us",symbol,period,None)?;
        let doc=crate::provider_bad_rows::load(root)?;
        gaps.item_ids.iter().filter_map(|id|doc.items.get(id)).filter_map(|i|crate::provider_bad_rows::bucket(&i.observation).transpose()).collect::<Result<BTreeSet<_>>>()?
    } else {BTreeSet::new()};
    let stored = crate::candle_csv::read(&path)?;
    if stored.is_empty() && !plan.missing.is_empty() && plan.missing.is_subset(&gap_buckets) {return Ok(vec![]);}
    anyhow::ensure!(
        crate::candle_wal::is_committed(root, &coord),
        "ls_no_data_without_proof: period WAL missing"
    );
    crate::candle_provenance::verify(root, &coord, &stored)?;
    let found: BTreeSet<_> = stored
        .iter()
        .filter_map(|r| bucket(&r.candle, period))
        .collect();
    anyhow::ensure!(
        plan.missing.difference(&found).all(|b|gap_buckets.contains(b)),
        "ls_no_data_without_proof: period buckets missing"
    );
    let proofs: BTreeSet<_> = stored
        .iter()
        .filter(|r| {
            bucket(&r.candle, period).is_some_and(|b| plan.missing.contains(&b))
                && !r.proof_id.is_empty()
        })
        .map(|r| r.proof_id.clone())
        .collect();
    anyhow::ensure!(
        !proofs.is_empty() || !gap_buckets.is_empty(),
        "ls_no_data_without_proof: period provenance missing"
    );
    Ok(proofs.into_iter().collect())
}

// Compare by logical bucket, allowing providers' date labels to differ. US prices
// are fractional: the domestic 0.5 KRW tolerance would miss small stock splits.
pub(super) fn mismatch(existing: &[Candle], incoming: &[Candle], period: &str) -> bool {
    let old: BTreeMap<_, _> = existing
        .iter()
        .filter_map(|c| bucket(c, period).map(|b| (b, c.close)))
        .collect();
    incoming.iter().any(|c| {
        bucket(c, period)
            .and_then(|b| old.get(&b))
            .is_some_and(|p| (p - c.close).abs() > 0.000001_f64.max(p.abs() * 1e-7))
    })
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
    let (guard, meter) = leg_guard(period, budget.walk_call_limit());
    let fetched = fetch_daily(
        state,
        DailyFetchRequest {
            sym,
            period,
            sdate: &plan.start.replace('-', ""),
            edate: &plan.end.replace('-', ""),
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
    let mut bars = to_store_candles(&fetch.candles);
    plan.retain(period, &mut bars);
    let existing = read_range(&state.data_root, period, &sym.symbol, None, None);
    let rebase = mismatch(&existing, &bars, period);
    if rebase {
        anyhow::ensure!(max_attempts.is_none(), "requires_rebase");
        let (guard, meter) = leg_guard(period, budget.walk_call_limit());
        let full = fetch_daily(
            state,
            DailyFetchRequest {
                sym,
                period,
                sdate: DAILY_FLOOR_DATE,
                edate: &plan.end.replace('-', ""),
                bucket_id,
                exact_target: target,
                max_pages: budget.page_limit(UPDATE_DAILY_MAX_PAGES),
                guard: Some(&guard),
                max_physical_attempts: None,
                weekend_now: now,
            },
        )
        .await;
        budget.spend_calls(meter.load(Ordering::Relaxed));
        let (full, _) = full.map_err(|e| anyhow!("recovery_conflict: {e:#}"))?;
        anyhow::ensure!(
            !full.truncated && full.end_signal.is_some(),
            "recovery_conflict: partial history"
        );
        bars = to_store_candles(&full.candles);
        plan.retain_rebase(period, &mut bars, &existing);
    }
    let stored_rows = write_period(&state.data_root, &sym.symbol, period, &bars, rebase).await?;
    let proof_ids = complete(&state.data_root, &sym.symbol, period, plan)?;
    Ok(UpdatePeriodOutcome {
        provider_gaps: if crate::provider_bad_rows::path(&state.data_root).try_exists()? {crate::provider_bad_rows::ingestion::gaps(&state.data_root,"us","us",&sym.symbol,period,None)?} else {Default::default()},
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
                .any(|c| bucket(c, &leg.period).is_some_and(|b| old.contains(&b)))
                && !mismatch(&stored, incoming, &leg.period),
            "recovery_conflict: KIS price basis overlap missing or changed"
        );
    }
    Ok(())
}

/// Initial backfill and legacy frozen work retain the same fail-closed rule.
pub(super) fn filter_closed(
    root: &str,
    period: &str,
    bars: &mut Vec<Candle>,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    if !matches!(period, "W" | "M" | "Y") || bars.is_empty() {
        return Ok(());
    }
    let engine = crate::candle_expectations::ExpectationEngine::load(Path::new(root), 0)?;
    let today = now
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let floor = bars
        .iter()
        .filter_map(|c| chrono::DateTime::from_timestamp(c.ts, 0))
        .map(|d| d.date_naive())
        .min()
        .unwrap_or(today);
    let allowed: BTreeSet<_> = crate::candle_due::BoundaryPlan::completed_periods_with_engine(
        &engine,
        "regular",
        "regular",
        period,
        today,
        (today - floor).num_days().max(0),
        now,
    )
    .into_iter()
    .map(|p| p.label)
    .collect();
    bars.retain(|c| bucket(c, period).is_some_and(|b| allowed.contains(&b)));
    Ok(())
}

/// Separate frozen period campaign, started only AFTER the D campaign settles.
/// Its checkpoint/budget never replaces the D cursor, denominator or retries.
/// A short slice yields to daily retry triggers; restart always dispatches D first.
pub(super) async fn run_campaign(state: &Arc<EngineState>, max_calls: u32) -> Result<()> {
    let mut st = checked_update_state(&state.data_root, true)?;
    let daily = checked_update_state(&state.data_root, false)?;
    let _permit =
        crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await?;
    drop(_permit);
    anyhow::ensure!(state.ls_auth.is_some(), "LS credentials absent");
    // Retire legacy collection entries once D has yielded. Corrupt legacy carry
    // data cannot block this independently frozen direct-provider campaign.
    if let Err(error) = crate::weekend_period_queue::WeekendPeriodQueue::open(&state.data_root) {
        tracing::warn!("legacy US period queue retirement unavailable: {error:#}");
    }
    let now = Utc::now();
    st.period_only = true;
    let legs = if st.resume_pending {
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
        // Even a calendar wait or a fully stored set is a completed scan, not a
        // runnable 36,609-coordinate placeholder denominator.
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
    st.stopped_because.clear();
    st.finished_at = None;
    st.started_at = now.to_rfc3339();
    st.started_at_et = et_wall_clock(now.timestamp());
    // Yield before the next scheduled D retry, and at most once a minute. The
    // existing transport/walk deadline bounds a request already in flight.
    let seconds = daily
        .daily_retries
        .iter()
        .filter_map(|r| chrono::DateTime::parse_from_rfc3339(&r.retry_at).ok())
        .map(|t| (t.timestamp() - now.timestamp()).max(0) as u64)
        .min()
        .unwrap_or(60)
        .min(60);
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
    incremental::run(
        &state.data_root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(max_calls),
        &incremental::Policy::production(seconds),
    )
    .await
}

#[cfg(test)]
#[path = "cal0i_tests.rs"]
mod tests;
