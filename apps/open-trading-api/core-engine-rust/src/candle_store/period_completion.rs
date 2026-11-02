//! CAL-0h: a domestic daily-campaign coordinate covers every missing closed
//! W/M/Y bucket since its first stored bucket (N1 eligibility for an empty
//! series). Its immutable plan lives in the existing campaign manifest; exhausted
//! bucket sets live in the existing updater checkpoint across campaigns.
//! No weekend queue, secondary manifest, inferred calendar or synthetic OHLCV.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PeriodCompletion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_start: Option<NaiveDate>,
    pub start: String,
    pub end: String,
    pub allowed: BTreeSet<String>,
    pub missing: BTreeSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeriodExhaustion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stored_hash: Option<String>,
    pub allowed: BTreeSet<String>,
    pub missing: BTreeSet<String>,
    pub campaign_id: String,
    pub error_class: String,
}

/// Retire only the same exhausted evidence, never the coordinate forever. A
/// newly closed bucket or a changed missing set permits a fresh budget. Manual
/// coordinate retries bypass campaign planning and keep their existing limits.
pub(super) fn skip_exhausted(
    root: &str,
    tasks: &mut [UpdateTask],
    progress: &mut UpdateProgress,
    now: &str,
) {
    for task in tasks {
        let coordinate = crate::candle_wal::coordinate(root, &csv_path(root, &task.venue, &task.period, &task.code));
        if coordinate.and_then(|c| super::period_reset::receiving(root, &c)).unwrap_or(true) {
            continue; // A capped first walk must retain the complete reset range.
        }
        let Some(old) = progress.period_exhausted.get(&task.key) else {
            continue;
        };
        if let Some(plan) = &task.catch_up {
            if old.allowed != plan.allowed
                || old.missing != plan.missing
                || old
                    .stored_hash
                    .as_ref()
                    .is_some_and(|hash| hash != &stored_hash(root, task))
            {
                progress.period_exhausted.remove(&task.key);
                continue;
            }
        } else {
            // Missing calendar authority must not erase exhaustion or its alert.
            // Only actual stored rows prove an externally repaired gap.
            let stored: BTreeSet<_> = read_candles(root, &task.venue, &task.period, &task.code)
                .iter()
                .filter_map(|c| bucket(c, &task.period))
                .collect();
            if old.missing.is_subset(&stored) {
                progress.period_exhausted.remove(&task.key);
                continue;
            }
        }
        let block = PlannedScopeBlock {
            scope: format!("period_exhausted:{}", task.key),
            reason: format!(
                "period_target_exhausted:count={},error={}",
                old.missing.len(),
                old.error_class
            ),
            proof_ids: std::iter::once(old.campaign_id.clone())
                .chain(old.missing.iter().cloned())
                .collect(),
        };
        apply_scope_block(progress, block, "error", now);
        task.catch_up = None;
    }
}

/// Persist after partial writes and terminal provider budgets, including LS-only
/// recovery conflicts: KIS cannot safely repair an adjusted-price mismatch.
/// Deferred/generation-busy coordinates are not exhausted. On crash recovery,
/// WAL-replayed terminals reach this same checkpoint before a new campaign.
pub(super) fn record_exhausted(root: &str, progress: &mut UpdateProgress, tasks: &[UpdateTask]) {
    for task in tasks {
        let Some(plan) = &task.catch_up else { continue };
        // Sequential first-attempt success has counters but no materialized
        // coordinate. Actual repaired rows must retire its old exhaustion too.
        if progress.period_exhausted.contains_key(&task.key) && plan.stored(root, task) {
            progress.period_exhausted.remove(&task.key);
            continue;
        }
        let Some(state) = progress.coordinates.get(&coordinate_id(progress, task)) else {
            continue;
        };
        let missing=plan.remaining(root,task);
        let known=crate::provider_bad_rows::ingestion::buckets_for_items(root,&state.provider_bad_rows).unwrap_or_default();
        let gap_only=matches!(state.coverage_state,UpdateCoverageState::ProviderGapUnhandled|UpdateCoverageState::ProviderGapExcluded) && !missing.is_empty() && missing.is_subset(&known);
        if state.coverage_state.is_complete() {
            progress.period_exhausted.remove(&task.key);
        } else if state.execution_state == UpdateExecutionState::Settled
            && (gap_only || state.kis_attempts >= 2 || state.last_error_class == "recovery_conflict")
            && state.last_error_class != "generation_busy"
        {
            progress.period_exhausted.insert(
                task.key.clone(),
                PeriodExhaustion {
                    stored_hash: Some(stored_hash(root, task)),
                    allowed: plan.allowed.clone(),
                    missing,
                    campaign_id: progress.campaign_id.clone(),
                    error_class: if gap_only {if state.coverage_state==UpdateCoverageState::ProviderGapExcluded {"provider_row_excluded"} else {"provider_row_pending"}.into()} else {state.last_error_class.clone()},
                },
            );
        }
    }
}

// Hash the stored values, not only bucket membership: an external price repair
// may unblock rebase without changing the missing set. Old checkpoints default
// to the pre-fix allowed/missing comparison until their next terminal attempt.
fn stored_hash(root: &str, task: &UpdateTask) -> String {
    crate::calendar_contract::hash(
        &serde_json::to_vec(&read_candles(root, &task.venue, &task.period, &task.code))
            .expect("stored candle serialization"),
    )
}

pub(crate) fn bucket(candle: &Candle, period: &str) -> Option<String> {
    DateTime::from_timestamp(candle.ts, 0)
        .map(|at| update_bucket_id(&at.date_naive().to_string(), period))
}

impl PeriodCompletion {
    /// Compatibility for pre-CAL-0h frozen coordinates and initial backfill.
    /// The caller keeps its existing coordinate identity and retry budget.
    pub(super) fn for_coordinate(
        root: &str,
        venue: &str,
        code: &str,
        period: &str,
        date: NaiveDate,
        now: DateTime<Utc>,
    ) -> Result<Option<Self>> {
        let mut tasks = [UpdateTask {
            venue: venue.into(),
            code: code.into(),
            period: period.into(),
            key: completed_key(venue, code, period),
            catch_up: None,
        }];
        plan_inner(root, &mut tasks, date, now, true)?;
        Ok(tasks[0].catch_up.take())
    }

    pub(super) fn stored(&self, root: &str, task: &UpdateTask) -> bool {
        self.remaining(root, task).is_empty()
    }

    fn remaining(&self, root: &str, task: &UpdateTask) -> BTreeSet<String> {
        let stored: BTreeSet<_> = read_candles(root, &task.venue, &task.period, &task.code)
            .iter()
            .filter_map(|c| bucket(c, &task.period))
            .collect();
        self.missing.difference(&stored).cloned().collect()
    }

    /// The requested end is not a sufficient guard: providers may return a
    /// forming or unverified row outside the range. Keep original rows only
    /// when their logical bucket was proved closed in the frozen plan.
    pub fn retain(&self, period: &str, rows: &mut Vec<Candle>) {
        rows.retain(|c| bucket(c, period).is_some_and(|b| self.allowed.contains(&b)));
    }

    /// Whole-history replacement must keep provider history predating the loaded
    /// calendar axis. N1 coverage is based on the provider row's physical date,
    /// even when its bucket crosses the floor. Rows inside coverage still need
    /// closed-bucket proof; a hole must never expand this history exception.
    /// Both the coverage floor and end are frozen with the campaign. Legacy plans
    /// without a floor keep the stricter allowed-only behavior.
    pub fn retain_rebase(&self, period: &str, rows: &mut Vec<Candle>, existing: &[Candle]) {
        let stored: BTreeSet<_> = existing.iter().filter_map(|c| bucket(c, period)).collect();
        let end = parse_target_date(&self.end);
        rows.retain(|c| {
            let Some(at) = DateTime::from_timestamp(c.ts, 0) else {
                return false;
            };
            let date = at.date_naive();
            // Existing history may have lost calendar authority since it was stored.
            // Keep only its provider replacement, never append an unknown new bucket.
            if bucket(c, period).is_some_and(|b| stored.contains(&b)) {
                return true;
            }
            if end.is_none_or(|end| date > end) {
                return false;
            }
            bucket(c, period).is_some_and(|b| self.allowed.contains(&b))
                || self.calendar_start.is_some_and(|floor| date < floor)
        });
    }
}

pub(super) fn plan(
    root: &str,
    tasks: &mut [UpdateTask],
    date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<()> {
    plan_inner(root, tasks, date, now, false)
}

fn plan_inner(
    root: &str,
    tasks: &mut [UpdateTask],
    date: NaiveDate,
    now: DateTime<Utc>,
    include_complete: bool,
) -> Result<()> {
    if !tasks
        .iter()
        .any(|t| matches!(t.period.as_str(), "W" | "M" | "Y"))
    {
        return Ok(());
    }
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?;
    let listing = owner.try_read_view()?.listing("kr")?;
    let listing: BTreeMap<_, _> = listing
        .entries()
        .iter()
        .map(|e| ((e.venue.as_str(), e.symbol.as_str()), e))
        .collect();
    // Same loaded-axis minimum as N1's CALENDAR_BEFORE_COVERAGE, not the
    // earliest confirmed bucket: an unverified leading bucket is NOT history
    // outside coverage. Missing authority grants no exception.
    let mut calendar_starts: BTreeMap<String, NaiveDate> = BTreeMap::new();
    if let Ok(calendar) = crate::data_integrity_ledger::load_market_calendar(root) {
        for entry in calendar.entries.iter().filter(|e| e.market == "kr") {
            if let Some(date) = parse_target_date(&entry.date) {
                calendar_starts
                    .entry(entry.venue.clone())
                    .and_modify(|start| *start = (*start).min(date))
                    .or_insert(date);
            }
        }
    }
    let mut bounds = BTreeMap::new();
    let mut floors: BTreeMap<(String, String), NaiveDate> = BTreeMap::new();
    let mut stored = BTreeMap::new();
    let mut reset_receiving = BTreeSet::new();
    for task in tasks
        .iter_mut()
        .filter(|t| matches!(t.period.as_str(), "W" | "M" | "Y"))
    {
        task.catch_up = None;
        let coordinate = crate::candle_wal::coordinate(root, &csv_path(root, &task.venue, &task.period, &task.code))?;
        let receiving = match super::period_reset::receiving(root, &coordinate) {
            Ok(receiving) => receiving,
            Err(error) => {
                tracing::warn!(%coordinate, %error, "period completion skipped reset coordinate");
                continue;
            }
        };
        let refresh = match crate::candle_wal::krx_finality::refreshable_provisional(
            root, &coordinate, &task.period, now) {
            Ok(refresh) => refresh,
            Err(error) => {
                tracing::warn!(%coordinate, %error, "period completion skipped unreadable finality coordinate");
                continue;
            }
        };
        if receiving {
            reset_receiving.insert(task.key.clone());
        }
        let rows = read_candles(root, &task.venue, &task.period, &task.code);
        let observed = rows
            .iter()
            .filter_map(|c| DateTime::from_timestamp(c.ts, 0))
            .map(|at| at.date_naive())
            .min();
        let eligibility = listing.get(&(task.venue.as_str(), task.code.as_str()));
        let n1_start = eligibility.and_then(|e| {
            [
                e.eligibility.listing_start_date.as_deref(),
                Some(e.eligibility.eligibility_start_date.as_str()),
            ]
            .into_iter()
            .flatten()
            .filter_map(parse_target_date)
            .max()
        });
        // U30 empty coordinates use the full declared history/backfill range.
        // N1 eligibility_start is a recent reconciliation window, and its
        // listing_start is only the first stored row, not a proven listing date.
        // Populated coordinates retain their observed floor.
        let floor = if rows.is_empty() || receiving {
            parse_target_date(FLOOR_DATE)
        } else {
            observed.or(n1_start)
        };
        let Some(floor) = floor else { continue };
        let ceiling = eligibility
            .and_then(|e| e.eligibility.eligibility_end_date.as_deref())
            .and_then(parse_target_date)
            .map(|d| update_bucket_id(&d.to_string(), &task.period));
        let group = (task.venue.clone(), task.period.clone());
        floors
            .entry(group)
            .and_modify(|d| *d = (*d).min(floor))
            .or_insert(floor);
        bounds.insert(
            task.key.clone(),
            (update_bucket_id(&floor.to_string(), &task.period), ceiling),
        );
        stored.insert(
            task.key.clone(),
            rows.iter()
                .filter(|c| !refresh.contains(&c.ts))
                .filter_map(|c| bucket(c, &task.period))
                .collect::<BTreeSet<_>>(),
        );
    }
    // Calendar work is shared per venue/timeframe, not repeated per symbol.
    // Scan from the actual storage/eligibility floor: an older interior hole
    // must not disappear merely because it falls outside a rolling lookback.
    let candidates: BTreeMap<_, _> = floors
        .into_iter()
        .map(|((venue, period), floor)| {
            let periods = crate::candle_due::BoundaryPlan::completed_periods(
                root,
                update_session(&venue),
                &venue,
                &period,
                date,
                (date - floor).num_days().max(0),
                now,
            );
            ((venue, period), periods)
        })
        .collect();
    for task in tasks {
        let Some((floor, ceiling)) = bounds.get(&task.key) else {
            continue;
        };
        let periods: Vec<_> = candidates[&(task.venue.clone(), task.period.clone())]
            .iter()
            .filter(|p| &p.label >= floor && ceiling.as_ref().is_none_or(|end| &p.label <= end))
            .collect();
        let Some(last) = periods.last() else {
            continue;
        };
        let allowed: BTreeSet<_> = periods.iter().map(|p| p.label.clone()).collect();
        let missing: BTreeSet<_> = allowed.difference(&stored[&task.key]).cloned().collect();
        let receiving = reset_receiving.contains(&task.key);
        if missing.is_empty() && !include_complete && !receiving {
            continue;
        }
        // Include the latest stored closed bucket in the same ranged request.
        // Its overlap detects adjusted-price changes before appending new rows.
        let overlap = periods
            .iter()
            .rev()
            .find(|p| stored[&task.key].contains(&p.label));
        let first = periods
            .iter()
            .find(|p| receiving || missing.contains(&p.label) || overlap.is_some_and(|o| o.label == p.label))
            .unwrap_or(last);
        let (start, _) = first.timeframe.bounds(first.first_trading_date)?;
        let (_, end) = last.timeframe.bounds(last.last_trading_date)?;
        task.catch_up = Some(PeriodCompletion {
            calendar_start: calendar_starts.get(&task.venue).copied(),
            start: start.to_string(),
            end: end.to_string(),
            allowed,
            missing,
        });
    }
    Ok(())
}

#[cfg(test)]
mod f1_tests {
    use super::*;
    #[test]
    fn unit2_known_gap_retires_general_period_fill_without_hiding_other_missing() {
        let root=std::env::temp_dir().join(format!("unit2-gap-owner-{}",crate::candle_wal::tx_id()));
        let _owner=crate::series_ledger_store::test_owner(&root);let root_str=root.to_str().unwrap();
        crate::provider_bad_rows::tests::initialize(root_str);
        let raw=serde_json::json!({"rt_cd":"0","output2":[{"stck_bsop_date":"20030102","stck_oprc":"100","stck_hgpr":"1","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"}]}).to_string();
        let mut proof=crate::candle_ingestion::ProviderProof{provider:"kis".into(),endpoint_tr:"FHKST03010100".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:Utc::now().to_rfc3339(),http_status:200,..Default::default()};
        let page=crate::provider_bad_rows::ingestion::classify(root_str,"gap-owner",&crate::provider_bad_rows::ingestion::Coordinate{market:"kr",venue:"krx",session:"J",symbol:"005930",period:"W"},&mut proof,None,|ts|Ok(Some(ts)),Utc::now(),false).unwrap();
        let mut task=UpdateTask{venue:"krx".into(),code:"005930".into(),period:"W".into(),key:"krx:005930:W".into(),catch_up:Some(PeriodCompletion{calendar_start:None,start:"2002-12-30".into(),end:"2003-01-05".into(),allowed:BTreeSet::from(["2003-W01".into()]),missing:BTreeSet::from(["2003-W01".into()])})};
        let mut progress=UpdateProgress{campaign_id:"unit2-gap".into(),target_date:"2003-01-05".into(),..Default::default()};
        let id=coordinate_id(&progress,&task);
        progress.coordinates.insert(id,UpdateCoordinateState{execution_state:UpdateExecutionState::Settled,coverage_state:UpdateCoverageState::ProviderGapUnhandled,kis_attempts:1,provider_bad_rows:vec![page.labels[0].bad_item_id.clone().unwrap()],..Default::default()});
        record_exhausted(root_str,&mut progress,&[task.clone()]);
        let saved=&progress.period_exhausted[&task.key];assert_eq!(saved.missing,task.catch_up.as_ref().unwrap().missing);assert_eq!(saved.error_class,"provider_row_pending");
        progress.period_exhausted.clear();task.catch_up.as_mut().unwrap().allowed.insert("2003-W02".into());task.catch_up.as_mut().unwrap().missing.insert("2003-W02".into());
        record_exhausted(root_str,&mut progress,&[task]);assert!(progress.period_exhausted.is_empty(),"unexplained missing bucket keeps its ordinary fill path");
        let _=std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn provisional_month_is_requested_again_at_next_trading_day_refresh() {
        let root = std::env::temp_dir().join(format!("f1-period-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root = root.to_str().unwrap();
        let at = |s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let ts = at("2026-09-01T00:00:00Z").timestamp();
        let page = crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
            raw_response: "{}".into(), response_hash: crate::candle_csv::sha(b"{}"),
            response_at: "2026-09-30T11:10:00Z".into(), ..Default::default()
        };
        crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(page);
            merge_write_kis(root, "krx", "M", "005930", &[Candle::new(ts, 100., 101., 99., 100., 1000.)]).await.unwrap();
        }).await;
        let task = || UpdateTask { venue: "krx".into(), code: "005930".into(), period: "M".into(),
            key: completed_key("krx", "005930", "M"), catch_up: None };
        for (time, refresh) in [("2026-09-30T11:10:00Z", false), ("2026-10-01T11:09:59Z", false),
                                ("2026-10-01T11:10:00Z", true)] {
            let now = at(time);
            let mut tasks = [task()];
            plan(root, &mut tasks, now.with_timezone(&crate::util::kst_offset()).date_naive(), now).unwrap();
            assert_eq!(tasks[0].catch_up.as_ref().is_some_and(|p| p.missing.contains("2026-09")), refresh, "{time}");
        }
        // One quarantined coordinate cannot cancel the healthy month's retry.
        let broken = csv_path(root, "krx", "M", "000001");
        std::fs::write(broken.with_extension("csv.recovery-conflict"), "fixture").unwrap();
        let mut tasks = [UpdateTask { code: "000001".into(), key: completed_key("krx", "000001", "M"), ..task() }, task()];
        let now = at("2026-10-01T11:10:00Z");
        plan(root, &mut tasks, now.date_naive(), now).unwrap();
        assert!(tasks[0].catch_up.is_none());
        assert!(tasks[1].catch_up.as_ref().unwrap().missing.contains("2026-09"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
