//! CAL-0j offline campaign replacement and coordinate WAL recovery regressions.
use super::*;

struct Fixture {
    root: String,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .join(format!(
                "cal0j-{}-{}",
                std::process::id(),
                crate::candle_wal::tx_id()
            ))
            .to_string_lossy()
            .into_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        // Legacy-coordinate WAL fixture: keep `LegacyV0` explicit so D511's
        // empty-store auto-initialization does not move these paths.
        let anchor = std::path::Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        Self {
            root,
            _owner: owner,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn at(date: &str) -> chrono::DateTime<Utc> {
    chrono::DateTime::parse_from_rfc3339(date)
        .unwrap()
        .with_timezone(&Utc)
}
fn old_campaign(root: &str) -> UsUpdateState {
    let sym = UsSymbol {
        security_key: None,
        symbol: "AAPL".into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        active: true,
        source: vec!["fixture".into()],
        extra: BTreeMap::new(),
    };
    let plan = target_plan(vec![sym]);
    let mut boundary = crate::candle_due::fixtures::boundary(
        NaiveDate::from_ymd_opt(2026, 9, 4).unwrap(),
        "regular",
        "regular",
    );
    boundary.decisions.retain(|tf, _| tf == "D");
    let mut legs = build_requested_update_legs(&plan, NaiveDate::from_ymd_opt(2026, 9, 4).unwrap(), &[]);
    legs.retain(|leg| leg.period == "D");
    assert_eq!(legs.len(), 1);
    let mut st = UsUpdateState {
        campaign_id: "us-equity-old".into(),
        target_date: "2026-09-04".into(),
        resume_pending: true,
        boundary_plan: boundary,
        regular_zero_scope_checked: true,
        frozen_work_ref: crate::candle_due::freeze_work(root, &(&plan, &legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: legs.len(),
            coordinates_hash: "old-frozen-hash".into(),
            ..Default::default()
        }),
        frozen_plan: Some(plan),
        frozen_legs: legs,
        legs_total: 1,
        daily_retries: vec![UsDailyRetry {
            symbol: "AAPL".into(),
            outcome: "exhausted_error".into(),
            attempts: 7,
            ..Default::default()
        }],
        ..Default::default()
    };
    st.period_exhausted.insert(
        "us:AAPL:W".into(),
        crate::candle_store::period_completion::PeriodExhaustion {
            stored_hash: None,
            allowed: ["2026-08-31".into()].into(),
            missing: ["2026-08-31".into()].into(),
            campaign_id: "old-period".into(),
            error_class: "exhausted".into(),
        },
    );
    save_update_state(root, &st);
    st
}
fn json(st: &UsUpdateState) -> serde_json::Value {
    serde_json::to_value(st).unwrap()
}

#[tokio::test]
async fn cal0j_stale_frozen_is_superseded_and_new_target_keeps_saved_results() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    let day = at("2026-09-04T00:00:00Z").timestamp();
    merge_write(
        &f.root,
        "D",
        "AAPL",
        &[Candle::new(day, 100.0, 101.0, 99.0, 100.0, 10.0)],
    )
    .await
    .unwrap();
    let path = csv_path(&f.root, "D", "AAPL");
    let saved = std::fs::read(&path).unwrap();
    let denominator = json(&st)["denominator"].clone();
    let manifest = st.frozen_work_ref.clone();
    let retry = st.daily_retries.clone();
    let periods = json(&st)["period_exhausted"].clone();
    st.done = 1;
    st.next_leg = 1;
    st.errors = 2;
    assert!(!prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap());
    assert_eq!(st.target_date, "2026-09-25");
    assert_ne!(st.campaign_id, "us-equity-old");
    let j = json(&st);
    let summary = &j["last_superseded"];
    assert_eq!(summary["reason"], "target_behind_latest_settled");
    assert_eq!(summary["campaign_id"], "us-equity-old");
    assert_eq!(summary["replacement_campaign_id"], st.campaign_id);
    assert_eq!(summary["done"], 1);
    assert_eq!(summary["next_leg"], 1);
    assert_eq!(summary["errors"], 2);
    assert_eq!(summary["legs_total"], 1);
    assert_eq!(summary["settled_at"], "2026-09-28T20:00:00+00:00");
    let archive: SupersededDailyCampaign =
        crate::candle_due::thaw_work(&f.root, summary["archive_ref"].as_str().unwrap()).unwrap();
    assert_eq!(archive.replacement_campaign_id, st.campaign_id);
    let archived = archive.state;
    assert_eq!(archived.stopped_because, "superseded");
    assert!(archived.execution_settled);
    assert!(!archived.coverage_complete);
    assert_eq!(json(&archived)["denominator"], denominator);
    assert_eq!(archived.frozen_work_ref, manifest);
    assert_eq!(st.daily_retries, retry);
    assert_eq!(j["period_exhausted"], periods);
    assert_eq!(std::fs::read(path).unwrap(), saved);
    assert!(st.denominator.is_none());
    assert!(st.frozen_work_ref.is_empty());
    assert_eq!(st.next_leg, 0);
    assert_eq!(json(&current_update_state(&f.root)), json(&st));
    let mut boundary = crate::candle_due::fixtures::boundary(
        NaiveDate::parse_from_str(&st.target_date, "%Y-%m-%d").unwrap(),
        "regular",
        "regular",
    );
    boundary.decisions.retain(|tf, _| tf == "D");
    let (plan, _): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&f.root, &manifest).unwrap();
    let mut legs = build_requested_update_legs(&plan, NaiveDate::parse_from_str(&st.target_date, "%Y-%m-%d").unwrap(), &[]);
    legs.retain(|leg| leg.period == "D");
    assert_eq!(
        catch_up_back_days(
            7,
            coverage(&f.root, "D", "AAPL")
                .as_ref()
                .map(|(_, to)| to.as_str()),
            "20260925"
        ),
        (31, false)
    );
    assert!(legs.iter().all(|l| l.target_date == "2026-09-25"));
    assert!(legs.iter().all(|l| l.period == "D"));
    st.boundary_plan = boundary;
    st.regular_zero_scope_checked = true;
    let mut executor = StoredDailyRequest {
        root: f.root.clone(),
        ends: vec![],
    };
    incremental::run(
        &f.root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(20),
        &incremental::Policy {
            deadline: None,
            delays: [std::time::Duration::ZERO; 2],
        },
    )
    .await
    .unwrap();
    assert_eq!(executor.ends, ["20260925"]);
    assert!(st.execution_settled);
    let stored = read_candles(&f.root, "D", "AAPL");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].ts, day);
    assert_eq!(stored[1].ts, at("2026-09-25T00:00:00Z").timestamp());
    // Observation-only widening retains the existing daily-retry contract.
    assert_eq!(
        incremental_daily_end("2026-09-25", Some("2026-09-28")),
        "20260928"
    );
}

#[test]
fn cal0j_same_or_future_target_keeps_frozen_campaign_byte_for_byte() {
    let f = Fixture::new();
    for now in ["2026-09-06T20:00:00Z", "2026-09-04T19:00:00Z"] {
        let mut st = old_campaign(&f.root);
        let before = json(&st);
        assert!(prepare_daily_target(&f.root, &mut st, true, at(now)).unwrap());
        assert_eq!(json(&st), before);
    }
}

#[test]
fn cal0j_restart_after_replacement_only_supersedes_once() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap();
    assert_eq!(st.target_date, "2026-09-25");
    let id = st.campaign_id.clone();
    for _ in 0..3 {
        st = current_update_state(&f.root);
        prepare_daily_target(&f.root, &mut st, false, at("2026-09-28T20:01:00Z")).unwrap();
        assert_eq!(st.campaign_id, id);
        assert_eq!(json(&st)["superseded_count"], 1);
    }
}

#[tokio::test]
async fn cal0j_inflight_and_committed_unapplied_wal_survive_replacement() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    let mut item = incremental::fresh(&st, &st.frozen_legs[0]);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.ls_attempts = 1;
    item.state.manual_retry_id = Some("manual-old".into());
    item.state.manual_retry_total_remaining = Some(19);
    st.inflight = Some(item.clone());
    let key = incremental::key(&item.leg);
    let path = csv_path(&f.root, "D", "AAPL");
    let day = at("2026-09-04T00:00:00Z").timestamp();
    merge_write(
        &f.root,
        "D",
        "AAPL",
        &[Candle::new(day, 100.0, 101.0, 99.0, 100.0, 10.0)],
    )
    .await
    .unwrap();
    let rows = crate::candle_csv::read(&path).unwrap();
    let permit = crate::series_ledger_store::legacy_write(&f.root).unwrap();
    let receipt =
        crate::candle_wal::test_committed_unapplied(&permit, &f.root, &path, &rows).unwrap();
    assert!(!prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap());
    assert!(st.inflight.is_none());
    let kept = &st.isolated[&key];
    assert_eq!(kept.state.ls_attempts, 1);
    assert_eq!(kept.state.manual_retry_total_remaining, Some(19));
    assert_eq!(kept.state.manual_retry_id.as_deref(), Some("manual-old"));
    assert!(kept.state.next_retry_at.is_some());
    for _ in 0..2 {
        let _recovered_owner = crate::series_ledger_store::test_recover_physical_store(&f.root);
    }
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 1);
    let coordinate = crate::candle_wal::coordinate(&f.root, &path).unwrap();
    assert!(crate::candle_wal::is_committed(&f.root, &coordinate).unwrap());
    assert_eq!(
        crate::candle_wal::test_committed_receipt(&f.root, &coordinate),
        receipt
    );
    let restarted = current_update_state(&f.root);
    assert_eq!(restarted.isolated[&key].state.ls_attempts, 1);
}

#[test]
fn cal0j_settled_daily_and_period_campaign_are_not_superseded() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    st.execution_settled = true;
    st.resume_pending = false;
    assert!(!prepare_daily_target(&f.root, &mut st, false, at("2026-09-28T20:00:00Z")).unwrap());
    assert!(json(&st)["last_superseded"].is_null());
    st = old_campaign(&f.root);
    st.period_only = true;
    let before = json(&st);
    assert!(prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap());
    assert_eq!(json(&st), before);
}

#[test]
fn cal0j_checkpoint_failure_leaves_old_campaign_retryable() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    let before = json(&st);
    let path = update_state_path(&f.root);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap(); // rename cannot publish over a directory
    assert!(prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).is_err());
    assert_eq!(json(&st), before);
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let mut restarted = current_update_state(&f.root);
    assert!(
        !prepare_daily_target(&f.root, &mut restarted, true, at("2026-09-28T20:00:00Z")).unwrap()
    );
    assert_eq!(json(&restarted)["superseded_count"], 1);
    assert!(restarted.running && restarted.resume_pending);
    assert!(replacement_is_pending(&restarted));
}

#[tokio::test]
async fn cal0j_prepare_only_wal_uses_existing_abort_recovery_after_replacement() {
    let f = Fixture::new();
    crate::collection_targets::test_admit(&f.root, &[], &["AAPL"]);
    let mut st = old_campaign(&f.root);
    let mut item = incremental::fresh(&st, &st.frozen_legs[0]);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.ls_attempts = 1;
    st.inflight = Some(item);
    let path = csv_path(&f.root, "D", "AAPL");
    let day = at("2026-09-04T00:00:00Z").timestamp();
    merge_write(
        &f.root,
        "D",
        "AAPL",
        &[
            Candle::new(day - 86400, 100.0, 101.0, 99.0, 100.0, 10.0),
            Candle::new(day, 100.0, 101.0, 99.0, 100.0, 10.0),
        ],
    )
    .await
    .unwrap();
    let rows = crate::candle_csv::read(&path).unwrap();
    let original = std::fs::read(&path).unwrap();
    let permit = crate::series_ledger_store::legacy_write(&f.root).unwrap();
    crate::candle_wal::test_prepared_uncommitted(&permit, &f.root, &path, &rows[..1]).unwrap();
    assert!(!prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap());
    for _ in 0..2 {
        let _recovered_owner = crate::series_ledger_store::test_recover_physical_store(&f.root);
    }
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 2);
    assert_eq!(
        crate::candle_ingestion::CandleIngestionService::open(&f.root)
            .unwrap()
            .snapshot()
            .len(),
        1
    );
    assert_eq!(st.isolated.len(), 1);
}

#[test]
fn cal0j_busy_backoff_and_exhaustion_survive_without_refilling_attempts() {
    let f = Fixture::new();
    let mut st = old_campaign(&f.root);
    let mut busy = incremental::fresh(&st, &st.frozen_legs[0]);
    busy.busy_retry_count = 5;
    busy.state.ls_attempts = 2;
    busy.state.last_error_class = "generation_busy".into();
    busy.state.next_retry_at = Some("2099-01-01T00:00:00Z".into());
    let key = incremental::key(&busy.leg);
    let before = serde_json::to_value(&busy).unwrap();
    st.isolated.insert(key.clone(), busy);
    prepare_daily_target(&f.root, &mut st, true, at("2026-09-28T20:00:00Z")).unwrap();
    assert_eq!(serde_json::to_value(&st.isolated[&key]).unwrap(), before);
    let restarted = current_update_state(&f.root);
    assert_eq!(
        serde_json::to_value(&restarted.isolated[&key]).unwrap(),
        before
    );
    assert_eq!(restarted.period_exhausted.len(), 1);
}

#[test]
fn cal0j_next_operating_window_and_twenty_hour_boundary_use_et() {
    let f = Fixture::new();
    for (instant, expected) in [
        ("2026-09-29T20:00:00Z", "2026-09-28"), // KST 9/30 05:00
        ("2026-09-29T23:59:59Z", "2026-09-28"),
        ("2026-09-30T00:00:00Z", "2026-09-29"),
    ] {
        let mut st = old_campaign(&f.root);
        prepare_daily_target(&f.root, &mut st, true, at(instant)).unwrap();
        assert_eq!(st.target_date, expected);
    }
}

/// Real incremental execution and CSV/WAL storage, synthetic provider response.
struct StoredDailyRequest {
    root: String,
    ends: Vec<String>,
}
impl incremental::Executor for StoredDailyRequest {
    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        _provider: crate::candle_store::UpdateProvider,
        budget: &'a mut RunBudget,
        _cap: Option<u8>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>>
    {
        Box::pin(async move {
            self.ends
                .push(incremental_daily_end(&leg.target_date, None));
            budget.spend_calls(1);
            let ts = NaiveDate::parse_from_str(&leg.target_date, "%Y-%m-%d")?
                .and_hms_opt(if leg.period == "1m" { 14 } else { 0 }, if leg.period == "1m" { 31 } else { 0 }, 0)
                .unwrap()
                .and_utc()
                .timestamp();
            let stored_rows = crate::candle_provenance::scope(async {
                let raw = r#"{"fixture":"offline campaign response"}"#;
                crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: "offline-campaign-fixture".into(),
                    request_date_end: incremental_daily_end(&leg.target_date, None),
                    raw_response: raw.into(),
                    response_hash: crate::candle_csv::sha(raw.as_bytes()),
                    ..Default::default()
                });
                merge_write(
                    &self.root,
                    &leg.period,
                    &leg.symbol.symbol,
                    &[Candle::new(ts, 101.0, 102.0, 100.0, 101.0, 20.0)],
                )
                .await
            })
            .await?;
            Ok(UpdatePeriodOutcome {
                provider_gaps:Default::default(),
                stored_rows,
                proof_ids: committed_target_proofs(
                    &self.root,
                    &leg.period,
                    &leg.symbol.symbol,
                    &leg.target_date,
                )?,
                observed_target_row: false,
                verified_target_zero_volume: false,
            })
        })
    }
}

#[tokio::test]
async fn degate_weekday_minute_plan_without_calendar_stores_response_and_finishes() {
    let f = Fixture::new();
    crate::collection_targets::test_admit(&f.root, &[], &["AAPL"]);
    let plan = target_plan(vec![UsSymbol { symbol:"AAPL".into(), exchcd:"82".into(),
        security_key: None,
        exchange:"NAS".into(), active:true, source:vec![], extra:BTreeMap::new() }]);
    let calendar = Path::new(&f.root).join("shared/market-calendar/market-ledger.json");
    std::fs::remove_file(&calendar).unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap(); // Friday.
    let mut legs = build_requested_update_legs(&plan, date, &plan.hot);
    legs.retain(|leg| leg.period == "1m");
    assert_eq!(legs.len(), 1);
    assert_eq!(legs[0].target_date, "2026-09-04");
    let mut st = UsUpdateState { campaign_id:"degate-minute".into(),
        target_date:date.to_string(), started_at:"2026-09-05T01:00:00Z".into(),
        boundary_plan:crate::candle_due::BoundaryPlan::load(&f.root,"regular","regular",date,
            at("2026-09-05T01:00:00Z")), ..Default::default() };
    assert!(st.boundary_plan.wait_calendar());
    assert!(!Path::new(&f.root).join("shared/market-calendar/market-ledger.json").exists());
    let mut executor = StoredDailyRequest { root:f.root.clone(), ends:vec![] };
    let mut budget = RunBudget::new(2);
    incremental::run(&f.root,&mut st,&legs,&mut executor,&mut budget,
        &incremental::Policy { deadline:None, delays:[std::time::Duration::ZERO;2] }).await.unwrap();
    assert_eq!(executor.ends, ["20260904"]);
    assert_eq!(budget.used, 1);
    assert_eq!(read_candles(&f.root,"1m","AAPL"), [
        Candle::new(at("2026-09-04T14:31:00Z").timestamp(),101.,102.,100.,101.,20.)
    ]);
    assert!(st.execution_settled && st.coverage_complete && !st.resume_pending);
    assert_eq!(st.stopped_because,"finished");
    assert_eq!(st.unresolved_count,0);
    assert!(st.boundary_plan.wait_calendar()); // Still a truthful diagnostic, no success fabrication.
}
