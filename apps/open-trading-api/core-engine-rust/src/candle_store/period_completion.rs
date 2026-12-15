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

/// BT #147: durable evidence that one KIS W/M/Y request traversed the complete
/// planned stored range to the target and ended in RangeComplete. Daily updates
/// may skip older windows only for coordinates that hold this proof (or a
/// settled period_reset whose receiving range already completed).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct PeriodVerification {
    pub coordinate: String,
    pub period: String,
    pub start: String,
    pub end: String,
    pub termination: String,
    pub last_page_proof_id: String,
    pub page_proof_sha256: String,
    pub verified_at: String,
}

pub(super) fn verification_path(root: &str, coordinate: &str) -> PathBuf {
    Path::new(root)
        .join("candle-ingestion/period-verification/coordinates")
        .join(format!("{}.json", crate::candle_csv::sha(coordinate.as_bytes())))
}

pub(super) fn verified(root: &str, coordinate: &str, period: &str) -> bool {
    if !matches!(period, "W" | "M" | "Y") {
        return false;
    }
    let path = verification_path(root, coordinate);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
        Err(error) => {
            tracing::warn!(%coordinate, %error, "period verification marker unreadable; requiring full range");
            return false;
        }
    };
    let marker: PeriodVerification = match serde_json::from_slice(&bytes) {
        Ok(marker) => marker,
        Err(error) => {
            tracing::warn!(%coordinate, %error, "period verification marker invalid; requiring full range");
            return false;
        }
    };
    if marker.coordinate != coordinate
        || marker.period != period
        || marker.termination != "range_complete"
        || marker.start.is_empty()
        || marker.end.is_empty()
        || marker.page_proof_sha256.is_empty()
    {
        tracing::warn!(%coordinate, %period, "period verification marker mismatch; requiring full range");
        return false;
    }
    true
}

pub(super) fn invalidate_verified(root: &str, coordinate: &str) -> Result<()> {
    let path = verification_path(root, coordinate);
    match std::fs::remove_file(&path) {
        Ok(()) => crate::backfill_util::sync_parent(&path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn record_verified(
    root: &str,
    coordinate: &str,
    task: &UpdateTask,
    start: &str,
    end: &str,
    last_page_proof_id: &str,
    page_proof_sha256: &str,
) -> Result<()> {
    if !matches!(task.period.as_str(), "W" | "M" | "Y") {
        return Ok(());
    }
    let marker = PeriodVerification {
        coordinate: coordinate.to_string(),
        period: task.period.clone(),
        start: start.to_string(),
        end: end.to_string(),
        termination: "range_complete".into(),
        last_page_proof_id: last_page_proof_id.to_string(),
        page_proof_sha256: page_proof_sha256.to_string(),
        verified_at: Utc::now().to_rfc3339(),
    };
    crate::backfill_util::write_atomic(
        &verification_path(root, coordinate),
        &serde_json::to_string(&marker)?,
    )
}

/// 저장 봉 집합의 해시. 가격 교정처럼 membership 이 그대로여도 값이 바뀐 경우를
/// 구분해야 하므로 봉 직렬화 전체를 해시한다(KR·US 공용).
pub(crate) fn candles_hash(rows: &[Candle]) -> String {
    crate::calendar_contract::hash(&serde_json::to_vec(rows).expect("candle encoding"))
}

/// 봉 ts 를 버킷 id 집합으로. KR·US 가 같은 버킷 판정(`bucket`)을 쓴다.
pub(crate) fn bucket_membership(rows: &[Candle], period: &str) -> BTreeSet<String> {
    rows.iter().filter_map(|c| bucket(c, period)).collect()
}

/// 봉 하나가 `[start, end]` 날짜 범위에 있는가. 일봉 계열 ts 는 날짜 표현이다.
pub(crate) fn candle_date_in_range(candle: &Candle, start: &str, end: &str) -> bool {
    DateTime::from_timestamp(candle.ts, 0).is_some_and(|at| {
        let date = at.date_naive().to_string();
        start <= date.as_str() && date.as_str() <= end
    })
}

pub(crate) fn has_candle_in_range(rows: &[Candle], start: &str, end: &str) -> bool {
    rows.iter().any(|c| candle_date_in_range(c, start, end))
}

/// 결손 bucket 이 전부 provider 결손으로 설명되는가 — 그러면 일반 재시도 대신
/// provider_row_pending/excluded 로 소진 기록한다.
pub(crate) fn gap_only_buckets(
    coverage: UpdateCoverageState,
    missing: &BTreeSet<String>,
    known: &BTreeSet<String>,
) -> bool {
    matches!(
        coverage,
        UpdateCoverageState::ProviderGapUnhandled | UpdateCoverageState::ProviderGapExcluded
    ) && !missing.is_empty()
        && missing.is_subset(known)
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
        let gap_only=gap_only_buckets(state.coverage_state,&missing,&known);
        if state.coverage_state.is_complete() {
            progress.period_exhausted.remove(&task.key);
        } else if state.execution_state == UpdateExecutionState::Settled
            && (gap_only || state.kis_attempts >= 2 || state.last_error_class == "recovery_conflict")
            && state.last_error_class != "generation_busy"
        {
            progress.period_exhausted.insert(
                task.key.clone(),
                PeriodExhaustion::build_exhaustion(
                    candles_hash(&read_candles(root, &task.venue, &task.period, &task.code)),
                    plan.allowed.clone(),
                    missing,
                    progress.campaign_id.clone(),
                    if gap_only {if state.coverage_state==UpdateCoverageState::ProviderGapExcluded {"provider_row_excluded"} else {"provider_row_pending"}.into()} else {state.last_error_class.clone()},
                ),
            );
        }
    }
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
        has_candle_in_range(
            &read_candles(root, &task.venue, &task.period, &task.code),
            &self.start,
            &self.end,
        )
    }

    fn remaining(&self, root: &str, task: &UpdateTask) -> BTreeSet<String> {
        let stored = bucket_membership(
            &read_candles(root, &task.venue, &task.period, &task.code),
            &task.period,
        );
        self.missing.difference(&stored).cloned().collect()
    }

    /// W/M/Y 요청 범위. `calendar_start: None` 은 달력 기대가 없다는 계약이다.
    pub(crate) fn for_range(floor: NaiveDate, target: NaiveDate, period: &str) -> Result<Self> {
        let timeframe = crate::candle_expectations::Timeframe::parse(period)?;
        Ok(Self {
            calendar_start: None,
            start: timeframe.bounds(floor.min(target))?.0.to_string(),
            end: target.to_string(),
            // Retain the old manifest fields without inferring market-day sets.
            allowed: BTreeSet::new(),
            missing: BTreeSet::new(),
        })
    }
}

impl PeriodExhaustion {
    pub(crate) fn build_exhaustion(
        stored_hash: String,
        allowed: BTreeSet<String>,
        missing: BTreeSet<String>,
        campaign_id: String,
        error_class: String,
    ) -> Self {
        Self {
            stored_hash: Some(stored_hash),
            allowed,
            missing,
            campaign_id,
            error_class,
        }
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
        // Retain the old manifest fields without inferring market-day sets.
        // calendar_start=None records the absent calendar expectation.
        task.catch_up = Some(PeriodCompletion::for_range(floor, date, &task.period)?);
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

    #[test]
    fn shared_helpers_keep_range_bucket_and_exhaustion_contracts() {
        let day = |d: &str| {
            let ts = DateTime::parse_from_rfc3339(&format!("{d}T00:00:00Z")).unwrap().timestamp();
            Candle::new(ts, 1., 2., 1., 2., 10.)
        };
        let rows = [day("2026-09-01"), day("2026-09-15")];
        assert!(has_candle_in_range(&rows, "2026-09-15", "2026-09-30"), "경계 포함");
        assert!(!has_candle_in_range(&rows, "2026-09-16", "2026-09-30"));
        assert_eq!(bucket_membership(&rows, "M").len(), 1);
        assert_ne!(candles_hash(&rows), candles_hash(&rows[..1]));
        let range = PeriodCompletion::for_range(
            NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            "M",
        )
        .unwrap();
        assert_eq!(range.calendar_start, None);
        assert_eq!(range.start, "2026-09-01");
        assert_eq!(range.end, "2026-10-03");
        assert!(range.allowed.is_empty() && range.missing.is_empty());
        let ex = PeriodExhaustion::build_exhaustion("h".into(), BTreeSet::new(), BTreeSet::new(), "c".into(), "e".into());
        assert_eq!(ex.stored_hash.as_deref(), Some("h"));
        let known = BTreeSet::from(["a".to_string()]);
        assert!(gap_only_buckets(UpdateCoverageState::ProviderGapUnhandled, &known, &known));
        assert!(!gap_only_buckets(UpdateCoverageState::ProviderGapUnhandled, &BTreeSet::new(), &known));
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
