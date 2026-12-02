//! Requested W/M/Y ranges. Calendar expectations remain diagnostic only.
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
        plan(root, &mut tasks, date, now)?;
        Ok(tasks[0].catch_up.take())
    }

    pub(super) fn stored(&self, root: &str, task: &UpdateTask) -> bool {
        read_candles(root, &task.venue, &task.period, &task.code).iter().any(|c| {
            DateTime::from_timestamp(c.ts, 0).is_some_and(|at| {
                let date = at.date_naive().to_string();
                date >= self.start && date <= self.end
            })
        })
    }

    fn remaining(&self, root: &str, task: &UpdateTask) -> BTreeSet<String> {
        let stored: BTreeSet<_> = read_candles(root, &task.venue, &task.period, &task.code)
            .iter()
            .filter_map(|c| bucket(c, &task.period))
            .collect();
        self.missing.difference(&stored).cloned().collect()
    }

}

pub(super) fn plan(
    root: &str,
    tasks: &mut [UpdateTask],
    date: NaiveDate,
    _now: DateTime<Utc>,
) -> Result<()> {
    for task in tasks.iter_mut().filter(|t| matches!(t.period.as_str(), "W" | "M" | "Y")) {
        task.catch_up = None;
        let coordinate = crate::candle_wal::coordinate(root,
            &csv_path(root, &task.venue, &task.period, &task.code))?;
        // A partially received reset keeps its full original range across restarts.
        let receiving = match super::period_reset::receiving(root, &coordinate) {
            Ok(receiving) => receiving,
            Err(error) => {
                tracing::warn!(%coordinate, %error, "period completion skipped reset coordinate");
                continue;
            }
        };
        let observed = read_candles(root, &task.venue, &task.period, &task.code)
            .iter().filter_map(|c| DateTime::from_timestamp(c.ts, 0))
            .map(|at| at.date_naive()).min();
        let floor = if receiving { None } else { observed }
            .unwrap_or(parse_target_date(FLOOR_DATE).expect("history floor"));
        let timeframe = crate::candle_expectations::Timeframe::parse(&task.period)?;
        task.catch_up = Some(PeriodCompletion {
            calendar_start: None,
            start: timeframe.bounds(floor.min(date))?.0.to_string(),
            end: date.to_string(),
            // Retain the old manifest fields without inferring market-day sets.
            // calendar_start=None records the absent calendar expectation.
            allowed: BTreeSet::new(),
            missing: BTreeSet::new(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod f1_tests {
    use super::*;
    #[test]
    fn unit2_known_gap_retires_general_period_fill_without_hiding_other_missing() {
        let root_dir = crate::test_temp::TestTempDir::new("unit2-gap-owner");
        let root = root_dir.to_path_buf();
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
    async fn provisional_month_does_not_gate_requested_range() {
        let root_dir = crate::test_temp::TestTempDir::new("f1-period");
        let root = root_dir.to_path_buf();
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
        for (time, _refresh) in [("2026-09-30T11:10:00Z", false), ("2026-10-01T11:09:59Z", false),
                                ("2026-10-01T11:10:00Z", true)] {
            let now = at(time);
            let mut tasks = [task()];
            plan(root, &mut tasks, now.with_timezone(&crate::util::kst_offset()).date_naive(), now).unwrap();
            assert_eq!(tasks[0].catch_up.as_ref().unwrap().end, now.date_naive().to_string(), "{time}");
        }
        // A diagnostic marker cannot hide either coordinate from planning.
        let broken = csv_path(root, "krx", "M", "000001");
        std::fs::write(broken.with_extension("csv.recovery-conflict"), "fixture").unwrap();
        let mut tasks = [UpdateTask { code: "000001".into(), key: completed_key("krx", "000001", "M"), ..task() }, task()];
        let now = at("2026-10-01T11:10:00Z");
        plan(root, &mut tasks, now.date_naive(), now).unwrap();
        assert!(tasks[0].catch_up.is_some());
        assert_eq!(std::fs::read(broken.with_extension("csv.recovery-conflict")).unwrap(), b"fixture");
        assert_eq!(tasks[1].catch_up.as_ref().unwrap().start, "2026-09-01");
        std::fs::remove_dir_all(root).unwrap();
    }
}
