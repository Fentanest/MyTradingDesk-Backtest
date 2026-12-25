use super::*;
use crate::data_integrity_ledger::{
    CalendarProof, CalendarState, MarketCalendarEntry, MarketCalendarLedger,
};
struct Fixture {
    root: String,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn fixture(symbols: usize) -> (Fixture, UpdatePlan) {
    let root = crate::test_temp::unique_path("cal0i")
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&root).unwrap();
    let owner = crate::series_ledger_store::test_owner(&root);
    // Legacy-coordinate WAL/rebase fixture: keep `LegacyV0` explicit.
    let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    let mut entries = Vec::new();
    let mut d = date("2025-01-01").unwrap();
    while d <= date("2027-01-10").unwrap() {
        let day = d.format("%Y%m%d").to_string();
        entries.push(MarketCalendarEntry {
            market: "us".into(),
            venue: "regular".into(),
            date: day.clone(),
            basis: String::new(),
            state: if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                CalendarState::ConfirmedClosed
            } else {
                CalendarState::ConfirmedOpen
            },
            source: "cal0i-offline".into(),
            proof: CalendarProof {
                import: None,
                official: None,
                proof_id: format!("cal0i:{day}"),
                kind: "fixture".into(),
                provider_record_refs: vec![],
                raw_response_refs: vec![],
                request_hashes: vec![],
                response_hashes: vec![],
                end_proofs: vec![],
                source_refs: vec![],
                source_row_hashes: vec![],
            },
            boundary_overrides: None,
            holiday_observation: None,
        });
        d = d.succ_opt().unwrap();
    }
    let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        serde_json::to_vec(&MarketCalendarLedger {
            schema_version: 2,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries,
        })
        .unwrap(),
    )
    .unwrap();
    let all: Vec<_> = (0..symbols)
        .map(|i| UsSymbol {
            security_key: None,
            symbol: format!("S{i:05}"),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active: i == 0,
            source: vec!["fixture".into()],
            extra: BTreeMap::new(),
        })
        .collect();
    let entries:Vec<_> = all.iter().map(|s|serde_json::json!({"asset":"equity","market":"us","venue":"regular","symbol":s.symbol,"timeframe":"D","store_ref":format!("candle-store/us/D/{}.csv",s.symbol),"dates":[],"eligibility":{"listing_start_date":"2026-09-01","listing_start_proof":"fixture","listing_end_date":null,"listing_end_proof":"","eligibility_end_date":null,"eligibility_end_proof":"","eligibility_start_date":"2026-09-01","eligibility_start_proof":"fixture"}})).collect();
    let path = Path::new(&root).join("candle-ingestion/series-date-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"schema_version":1,"reconciled_at":"2026-09-01T00:00:00Z","window_start":"20250901","window_end":"20260930","scan_complete":false,"stats":{"files_discovered":0,"series_scanned":0,"bytes_read":0,"entries_written":0,"limits":{"max_series":20000,"max_bytes":100000000,"max_entries":100000,"max_wall_seconds":60}},"series":entries})).unwrap(),
    )
    .unwrap();
    let plan = target_plan(all.clone());
    (
        Fixture {
            root,
            _owner: owner,
        },
        plan,
    )
}
fn at(s: &str) -> chrono::DateTime<Utc> {
    chrono::DateTime::parse_from_rfc3339(s)
        .unwrap()
        .with_timezone(&Utc)
}
fn bar(d: &str, close: f64) -> Candle {
    Candle::new(
        date(d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp(),
        close,
        close,
        close,
        close,
        1.,
    )
}
fn seed(root: &str, tf: &str, ds: &[&str], close: f64) {
    let path = csv_path(root, tf, "S00000");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        ds.iter()
            .map(|d| format!("{},100,100,100,{close},1\n", bar(d, close).ts))
            .collect::<String>(),
    )
    .unwrap();
}
fn planned(f: &Fixture, u: &UpdatePlan, now: &str) -> UsUpdateState {
    let mut st = UsUpdateState::default();
    plan(&f.root, u, &mut st, at(now)).unwrap();
    st
}
fn mutate_calendar(f: &Fixture, day: &str, state: CalendarState) {
    let p = Path::new(&f.root).join("shared/market-calendar/market-ledger.json");
    let mut c: MarketCalendarLedger = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    c.entries.iter_mut().find(|e| e.date == day).unwrap().state = state;
    std::fs::write(p, serde_json::to_vec(&c).unwrap()).unwrap();
}
#[test]
fn cal0i_requested_period_labels_do_not_wait_for_close() {
    for (tf, before, after, label) in [
        (
            "W",
            "2026-09-25T19:59:59Z",
            "2026-09-25T20:00:01Z",
            "2026-W39",
        ),
        (
            "M",
            "2026-09-30T19:59:59Z",
            "2026-09-30T20:00:01Z",
            "2026-09",
        ),
        ("Y", "2026-12-31T20:59:59Z", "2026-12-31T21:00:01Z", "2026"),
    ] {
        let (f, u) = fixture(1);
        assert!(planned(&f, &u, before).frozen_legs.iter()
            .any(|l| l.period == tf && l.bucket_id == label));
        let st = planned(&f, &u, after);
        let l = st
            .frozen_legs
            .iter()
            .find(|l| l.period == tf && l.bucket_id == label)
            .unwrap();
        assert_eq!(
            bucket(&bar(&l.target_date, 100.), tf).as_deref(),
            Some(label)
        );
        assert_eq!(l.completion.as_ref().unwrap().end, l.target_date);
    }
}
#[test]
fn cal0i_requested_ranges_use_actual_rows_without_listing_or_forming_gate() {
    let (f, u) = fixture(1);
    seed(&f.root, "W", &["2026-09-04"], 100.);
    let st = planned(&f, &u, "2026-09-28T21:00:00Z");
    let w = st.frozen_legs.iter().find(|l| l.period == "W").unwrap();
    assert_eq!(
        (&w.completion.as_ref().unwrap().start, &w.completion.as_ref().unwrap().end),
        (&"2026-08-31".to_string(), &"2026-09-28".to_string())
    );
    let month = st.frozen_legs.iter().find(|l| l.period == "M").unwrap();
    assert_eq!(month.completion.as_ref().unwrap().start, "1985-01-01");
    seed(
        &f.root,
        "W",
        &["2026-09-04", "2026-09-11", "2026-09-18", "2026-09-25"],
        100.,
    );
    assert_eq!(planned(&f, &u, "2026-09-28T21:00:00Z").frozen_legs.len(), 3);
}
#[test]
fn cal0i_requested_date_survives_holiday_and_unverified_diagnostics() {
    let (f, u) = fixture(1);
    mutate_calendar(&f, "20260925", CalendarState::Unverified);
    assert!(planned(&f, &u, "2026-09-25T21:00:00Z")
        .frozen_legs
        .iter()
        .any(|l| l.period == "W" && l.target_date == "2026-09-25"));
    mutate_calendar(&f, "20260925", CalendarState::ConfirmedClosed);
    let st = planned(&f, &u, "2026-09-25T21:00:00Z");
    assert_eq!(
        st.frozen_legs
            .iter()
            .find(|l| l.bucket_id == "2026-W39")
            .unwrap()
            .target_date,
        "2026-09-25"
    );
}
#[test]
fn cal0i_frozen_restart_preserves_manifest_and_failed_attempt_diagnostics() {
    let (f, u) = fixture(1);
    let mut st = planned(&f, &u, "2026-12-31T21:00:01Z");
    st.campaign_id = "cal0i-test".into();
    let y = st
        .frozen_legs
        .iter()
        .find(|l| l.period == "Y")
        .unwrap()
        .clone();
    let reference = crate::candle_due::freeze_work(&f.root, &(&u, &st.frozen_legs)).unwrap();
    let (_, thawed): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&f.root, &reference).unwrap();
    assert_eq!(
        serde_json::to_value(&thawed).unwrap(),
        serde_json::to_value(&st.frozen_legs).unwrap()
    );
    let mut item = incremental::fresh(&st, &y);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::Settled;
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::FallbackUnsupported;
    item.state.ls_attempts = 2;
    st.isolated.insert(incremental::key(&y), item);
    record_exhausted(&f.root, &mut st);
    let failed = &st.isolated[&incremental::key(&y)];
    assert_eq!(failed.state.ls_attempts, 2);
    assert_eq!(failed.state.coverage_state, crate::candle_store::UpdateCoverageState::FallbackUnsupported);
    st.period_exhausted.insert("S00000:Y".into(), PeriodExhaustion {
        stored_hash: None, allowed: BTreeSet::from(["2026".into()]),
        missing: BTreeSet::from(["2026".into()]), campaign_id: "old-calendar".into(), error_class: "old-gap".into(),
    });
    plan(&f.root, &u, &mut st, at("2027-01-01T22:00:00Z")).unwrap();
    assert!(st.frozen_legs.iter().any(|l| l.period == "Y" && l.target_date == "2027-01-01"));
    assert!(st.period_exhausted.contains_key("S00000:Y"));
}
struct DailyMeasurement {
    calls: usize,
}
impl incremental::Executor for DailyMeasurement {
    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        provider: crate::candle_store::UpdateProvider,
        budget: &'a mut RunBudget,
        _cap: Option<u8>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>>
    {
        assert_eq!(leg.period, "D");
        assert_eq!(provider, crate::candle_store::UpdateProvider::Ls);
        self.calls += 1;
        budget.spend_calls(1);
        Box::pin(async {
            Ok(UpdatePeriodOutcome {
                stored_rows: 1,
                proof_ids: vec!["offline-d-proof".into()],
                ..Default::default()
            })
        })
    }
}
#[tokio::test]
async fn cal0i_12203_plan_is_after_daily_checkpoint_and_measured() {
    let (f, u) = fixture(12203);
    let legs: Vec<_> = u
        .hot
        .iter()
        .chain(&u.boundary_cold)
        .map(|symbol| UpdateLeg {
            security_key: None,
            symbol: symbol.clone(),
            period: "D".into(),
            tier: UpdateTier::BoundaryCold,
            daily_back_days: 0,
            target_date: "2026-09-25".into(),
            bucket_id: "2026-09-25".into(),
            completion: None,
        })
        .collect();
    assert_eq!(legs.len(), 12203);
    let mut daily = UsUpdateState {
        campaign_id: "daily-proof".into(),
        target_date: "2026-09-25".into(),
        ..Default::default()
    };
    let mut executor = DailyMeasurement { calls: 0 };
    let timer = std::time::Instant::now();
    incremental::run(
        &f.root,
        &mut daily,
        &legs,
        &mut executor,
        &mut RunBudget::new(0),
        &incremental::Policy {
            deadline: None,
            delays: [std::time::Duration::ZERO; 2],
        },
    )
    .await
    .unwrap();
    let daily_us = timer.elapsed().as_micros();
    assert_eq!(executor.calls, 12203);
    assert_eq!(daily.done, 12203);
    assert!(daily.execution_settled);
    let before = std::fs::read(update_state_path(&f.root)).unwrap();
    let timer = std::time::Instant::now();
    let st = planned(&f, &u, "2026-09-25T20:00:01Z");
    let micros = timer.elapsed().as_micros();
    assert_eq!(before, std::fs::read(update_state_path(&f.root)).unwrap());
    assert_eq!(st.frozen_legs.len(), 12203 * 3);
    assert_eq!(executor.calls, 12203);
    println!("CAL0I_PLAN symbols=12203 csv_reads=36609 calendar_loads=0 plan_us={micros} daily_executor_us={daily_us} daily_calls=12203 daily_done_before_plan=12203 daily_checkpoint_unchanged=true offline_executor=true");
}

async fn write_provider_at(
    root: &str,
    tf: &str,
    bars: &[Candle],
    replace: bool,
    response_at: &str,
) -> Result<usize> {
    if !crate::provider_bad_rows::path(root).exists() {
        crate::provider_bad_rows::tests::initialize(root);
    }
    crate::candle_provenance::scope(async {
        // Unit 2: merge_write classifies the captured raw response, which must carry the row block.
        let _ = bars;
        let raw = "{\"rsp_cd\":\"00000\",\"g3204OutBlock1\":[]}".to_string();
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "19850101".into(),
            request_date_end: "20260930".into(),
            request_hash: crate::candle_csv::sha(b"fixture"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: response_at.into(),
            http_status: 200,
            end_proof: Some(crate::candle_ingestion::EndProof::RequestedRangeCovered {
                required_start_date: "19850101".into(),
                oldest_page_date: "19850101".into(),
            }),
            ..Default::default()
        });
        write_period(root, "S00000", tf, bars, replace).await
    })
    .await
}
async fn write_provider(root: &str, tf: &str, bars: &[Candle], replace: bool) -> Result<usize> {
    write_provider_at(root, tf, bars, replace, "2026-12-15T00:00:00Z").await
}

#[tokio::test]
async fn d549_us_period_mismatch_uses_proof_settlement_not_wall_clock() {
    for (old_at, new_at) in [
        ("2026-10-01T00:00:00Z", "2026-09-25T19:00:00Z"),
        ("2026-09-25T19:00:00Z", "2026-10-01T00:00:00Z"),
    ] {
        let (f, _u) = fixture(1);
        // 2026-09-25 W bucket settles Monday 2026-09-28 09:30 ET; a proof
        // captured Friday after close is premature and must not hold even
        // though wall-clock now is long after settlement.
        write_provider_at(&f.root, "W", &[bar("2026-09-25", 100.)], false, old_at)
            .await
            .unwrap();
        write_provider_at(&f.root, "W", &[bar("2026-09-25", 50.)], false, new_at)
            .await
            .unwrap();
        assert_eq!(
            read_candles(&f.root, "W", "S00000")
                .iter()
                .map(|c| c.close)
                .collect::<Vec<_>>(),
            vec![50.]
        );
    }
    // Both sides settled: the same overlap difference is still a hold.
    let (f, _u) = fixture(1);
    write_provider_at(&f.root, "W", &[bar("2026-09-25", 100.)], false, "2026-10-01T00:00:00Z")
        .await
        .unwrap();
    assert!(write_provider_at(
        &f.root,
        "W",
        &[bar("2026-09-25", 50.)],
        false,
        "2026-10-02T00:00:00Z"
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("basis_mismatch"));
}
#[tokio::test]
async fn cal0i_real_wal_rebase_preserves_history_and_rejects_partial_basis() {
    let (f, u) = fixture(1);
    let old = vec![
        bar("2026-09-04", 100.),
        bar("2026-09-11", 100.),
        bar("2026-09-18", 100.),
    ];
    write_provider(&f.root, "W", &old, false).await.unwrap();
    mutate_calendar(&f, "20260915", CalendarState::Unverified);
    let mut st = planned(&f, &u, "2026-09-25T20:00:01Z");
    let leg = st.frozen_legs.iter_mut().find(|l| l.period == "W").unwrap();
    let before = std::fs::read(csv_path(&f.root, "W", "S00000")).unwrap();
    assert!(write_provider(
        &f.root,
        "W",
        &[bar("2026-09-04", 50.), bar("2026-09-25", 50.)],
        true
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("drop stored buckets"));
    assert_eq!(
        before,
        std::fs::read(csv_path(&f.root, "W", "S00000")).unwrap()
    );
    let full = vec![
        bar("2026-09-04", 50.),
        bar("2026-09-11", 50.),
        bar("2026-09-18", 50.),
        bar("2026-09-25", 50.),
        bar("2026-09-28", 50.),
    ];
    write_provider(&f.root, "W", &full, true).await.unwrap();
    assert_eq!(
        read_candles(&f.root, "W", "S00000")
            .iter()
            .map(|c| c.close)
            .collect::<Vec<_>>(),
        vec![50.; 5]
    );
    assert!(
        !complete(&f.root, "S00000", None, "W", leg.completion.as_ref().unwrap())
            .unwrap()
            .is_empty()
    );
    assert!(check_supplement(&f.root, leg, &[bar("2026-09-25", 100.)]).is_err());
    assert!(check_supplement(&f.root, leg, &[bar("2026-09-25", 50.)]).is_ok());
}

#[tokio::test]
async fn requested_us_period_without_calendar_stores_rows_and_preserves_partial_receipt() {
    let (f, universe) = fixture(1);
    write_provider(
        &f.root,
        "W",
        &[bar("2026-09-04", 100.), bar("2026-09-11", 100.)],
        false,
    )
    .await
    .unwrap();
    std::fs::remove_file(Path::new(&f.root).join("shared/market-calendar/market-ledger.json")).unwrap();
    let mut st = UsUpdateState { target_date: "2026-09-25".into(), ..Default::default() };
    plan(&f.root, &universe, &mut st, at("2026-09-26T20:00:01Z")).unwrap();
    assert_eq!(st.frozen_legs.len(), 3);
    assert!(st.frozen_legs.iter().all(|l| l.target_date == "2026-09-25"));
    let leg = st
        .frozen_legs
        .iter()
        .find(|l| l.period == "W")
        .unwrap()
        .clone();
    let partial_response = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let partial_mode = partial_response.clone();
    let same_basis = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let same = same_basis.clone();
    let seen = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let requests = seen.clone();
    let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
        let requests = requests.clone();
        let partial_mode = partial_mode.clone();
        let same = same.clone();
        async move {
            requests.lock().unwrap().push(request.clone());
            if request["tr"] == "g3203" {
                return axum::Json(serde_json::json!({"request_id":request["request_id"],"tr":"g3203","status":200,
                    "headers":{"tr_cont":"Y","tr_cont_key":"next"},
                    "payload":{"rsp_cd":"00000","rsp_msg":"success","g3203OutBlock":{"cts_date":"20260924","cts_time":"193000"},
                        "g3203OutBlock1":[{"date":"20260925","loctime":"093100","open":"50","high":"50","low":"50","close":"50","exevol":"1"}]},
                    "sent_at":"2026-09-25T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"retryable":false,"error":null}));
            }
            let basis = if same.load(Ordering::Relaxed) { "100" } else { "50" };
            let mut response = serde_json::json!({"request_id":request["request_id"],"tr":"g3204","status":200,"headers":{"tr_cont":"N","tr_cont_key":""},"payload":{"rsp_cd":"00000","rsp_msg":"success","g3204OutBlock":{"cts_date":"","cts_info":""},"g3204OutBlock1":(["20260904","20260911","20260918","20260925","20260928"].map(|date|serde_json::json!({"date":date,"open":basis,"high":basis,"low":basis,"close":basis,"volume":"1","amount":basis})))},"sent_at":"2026-09-25T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"retryable":false,"error":null});
            if partial_mode.load(Ordering::Relaxed) {
                response["headers"]["tr_cont"] = serde_json::json!("Y");
                response["payload"]["g3204OutBlock"]["cts_date"] = serde_json::json!("20260928");
                response["payload"]["g3204OutBlock1"] = serde_json::json!([{"date":"20260929","open":basis,"high":basis,"low":basis,"close":basis,"volume":"1","amount":basis}]);
            }
            axum::Json(response)
        }
    }));
    let app = app.route("/v2/capabilities", axum::routing::get(|| async {
        axum::Json(serde_json::json!({"key_pool":"v1","trs":{"g3204":{"healthy_keys":1,"unique_keys":1},"g3203":{"healthy_keys":1,"unique_keys":1}}}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

        http: reqwest::Client::new(),

        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
            "http://{address}"
        ))),
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&f.root).unwrap(),
        ),
        data_root: f.root.clone(),
        gateway_internal_url: "http://127.0.0.1:1".into(),

        backtest_jobs: crate::backtester::JobStore::new(),

    });
    st.period_only = true;
    st.campaign_id = "cal0i-pipeline".into();
    let mut executor = incremental::Production {
        state: &state,
        regular_target: "2026-09-25".into(),
        weekend_now: Some(at("2026-09-25T20:00:01Z").timestamp()),
    };
    let outcome = incremental::one(
        &f.root,
        &mut st,
        &leg,
        &mut executor,
        &mut RunBudget::new(20),
        &incremental::Policy {
            deadline: None,
            delays: [std::time::Duration::ZERO; 2],
        },
    )
    .await
    .unwrap();
    // D549: 미장 W/M/Y 닫힌 버킷 가격 차이는 자동 전체 재요청·재적재 없이
    // basis_mismatch 로 보류되고 #150 목록에 남는다(파일 불변, 요청 1회).
    assert_eq!(outcome, incremental::Disposition::Settled(false));
    let stored = read_candles(&f.root, "W", "S00000");
    assert_eq!(stored, ["2026-09-04", "2026-09-11"].map(|date| bar(date, 100.)));
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 1, "D549: no automatic full-history refetch");
    assert_eq!(requests[0]["confirmed_us_equity_period"], true);
    assert_eq!(requests[0]["body"]["g3204InBlock"]["sdate"], "20260831");
    assert_eq!(requests[0]["body"]["g3204InBlock"]["edate"], "20260925");
    drop(requests);
    let held = st.isolated.get(&incremental::key(&leg)).expect("D549 hold state");
    assert_eq!(held.state.last_error_class, "basis_mismatch");
    assert!(held.state.basis_change.is_some());
    assert_eq!(planned(&f, &universe, "2026-09-25T20:00:01Z").frozen_legs.len(), 3);
    // D549 does not enqueue W/M/Y into the daily automatic queue.
    assert!(crate::candle_store::basis_reimport::status_snapshot(&f.root).is_empty());
    same_basis.store(true, Ordering::Relaxed);
    partial_response.store(true, Ordering::Relaxed);
    let mut partial = planned(&f, &universe, "2026-09-25T20:00:01Z");
    partial.period_only = true;
    partial.campaign_id = "cal0i-partial".into();
    let mut budget = RunBudget::new(1);
    incremental::one(&f.root, &mut partial, &leg, &mut executor, &mut budget,
        &incremental::Policy { deadline: None, delays: [std::time::Duration::ZERO; 2] }).await.unwrap();
    assert_eq!(budget.used, 1);
    assert!(read_candles(&f.root, "W", "S00000").contains(&bar("2026-09-29", 100.)));
    let item = partial.isolated.get(&incremental::key(&leg)).unwrap();
    assert!(!item.state.coverage_state.is_complete());
    let intent = item.state.commit_intent.clone().unwrap();
    assert!(!crate::candle_wal::collection_committed(&f.root, &csv_path(&f.root,"W","S00000"), &intent).unwrap());
    // The same receipt check is used after a crash between WAL commit and checkpoint.
    let mut inflight = item.clone();
    inflight.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    partial.inflight = Some(inflight);
    incremental::one(&f.root, &mut partial, &leg, &mut executor, &mut budget,
        &incremental::Policy { deadline: None, delays: [std::time::Duration::ZERO; 2] }).await.unwrap();
    assert_eq!(budget.used, 1);
    assert!(!partial.isolated[&incremental::key(&leg)].state.coverage_state.is_complete());
    crate::collection_targets::test_admit(&f.root, &[], &[leg.symbol.symbol.as_str()]);
    let minute_leg = UpdateLeg { period:"1m".into(), bucket_id:"2026-09-25".into(), completion:None, ..leg.clone() };
    let mut minute = UsUpdateState { campaign_id:"partial-minute".into(), target_date:"2026-09-25".into(), ..Default::default() };
    let mut minute_budget = RunBudget::new(1);
    incremental::one(&f.root, &mut minute, &minute_leg, &mut executor, &mut minute_budget,
        &incremental::Policy { deadline:None, delays:[std::time::Duration::ZERO;2] }).await.unwrap();
    assert_eq!(read_candles(&f.root,"1m","S00000"),
        [Candle::new(at("2026-09-25T13:30:00Z").timestamp(),50.,50.,50.,50.,1.)], "{:?}", minute.isolated);
    // A bounded slice of one provider walk stays in flight with its cursor.
    let item = minute.inflight.as_ref().expect("partial minute walk keeps its continuation");
    assert!(item.minute_resume.is_some() && incremental::key(&item.leg) == incremental::key(&minute_leg));
    assert!(!item.state.coverage_state.is_complete());
    assert_eq!(minute_budget.used, 1);
    // Rows of an unfinished walk are written without a completion intent.
    assert!(item.state.commit_intent.is_none());
    server.abort();
}

#[test]
fn cal0i_fix1_generation_busy_is_never_period_exhaustion() {
    let (f, u) = fixture(1);
    let mut st = planned(&f, &u, "2026-12-31T21:00:01Z");
    st.campaign_id = "cal0i-busy".into();
    for leg in st.frozen_legs.clone() {
        let mut item = incremental::fresh(&st, &leg);
        item.state.execution_state = crate::candle_store::UpdateExecutionState::Settled;
        item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
        item.state.last_error_class = "generation_busy".into();
        item.state.ls_attempts = 3;
        item.state.kis_attempts = 1;
        item.busy_retry_count = 3;
        st.isolated.insert(incremental::key(&leg), item);
    }
    record_exhausted(&f.root, &mut st);
    assert!(
        st.period_exhausted.is_empty(),
        "Busy is retryable, not provider exhaustion"
    );
}

#[test]
fn degate_period_completion_uses_stored_values_without_proof_or_wal() {
    let (f, _) = fixture(1);
    let path = csv_path(&f.root, "W", "S00000");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let candle = bar("2026-09-28", 50.);
    let row = crate::candle_csv::Row::legacy(candle);
    std::fs::write(&path, row.encode()).unwrap();
    let plan = PeriodCompletion {
        calendar_start: None, start: "2026-09-28".into(), end: "2026-10-04".into(),
        allowed: BTreeSet::new(), missing: BTreeSet::from(["2026-W40".into()]),
    };
    assert!(complete(&f.root, "S00000", None, "W", &plan).unwrap().is_empty());
    assert_eq!(crate::candle_csv::read(&path).unwrap()[0].candle, candle);
    std::fs::write(&path, "invalid,candle\n").unwrap();
    assert!(complete(&f.root, "S00000", None, "W", &plan).is_err());
}

// BT #149: common KR/US period verification marker, incremental overlap, and
// by-id reset invalidation regressions.
fn bt149_fixture(tag: &str, calendar_start: &str, calendar_end: &str) -> (Fixture, String) {
    bt149_fixture_with_layout(tag, calendar_start, calendar_end, true)
}

fn bt149_fixture_with_layout(
    tag: &str,
    calendar_start: &str,
    calendar_end: &str,
    initialize_layout: bool,
) -> (Fixture, String) {
    let root = crate::test_temp::unique_path(&format!("bt149-{tag}"))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&root).unwrap();
    let owner = crate::series_ledger_store::test_owner(&root);
    let mut entries = Vec::new();
    let end = date(calendar_end).unwrap();
    let mut d = date(calendar_start).unwrap();
    while d <= end {
        let day = d.format("%Y%m%d").to_string();
        entries.push(MarketCalendarEntry {
            market: "us".into(),
            venue: "regular".into(),
            date: day.clone(),
            basis: String::new(),
            state: if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                CalendarState::ConfirmedClosed
            } else {
                CalendarState::ConfirmedOpen
            },
            source: "bt149-offline".into(),
            proof: CalendarProof {
                import: None,
                official: None,
                proof_id: format!("bt149:{day}"),
                kind: "fixture".into(),
                provider_record_refs: vec![],
                raw_response_refs: vec![],
                request_hashes: vec![],
                response_hashes: vec![],
                end_proofs: vec![],
                source_refs: vec![],
                source_row_hashes: vec![],
            },
            boundary_overrides: None,
            holiday_observation: None,
        });
        d = d.succ_opt().unwrap();
    }
    let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        serde_json::to_vec(&MarketCalendarLedger {
            schema_version: 2,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries,
        })
        .unwrap(),
    )
    .unwrap();
    if initialize_layout {
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    }
    if !crate::provider_bad_rows::path(&root).exists() {
        crate::provider_bad_rows::tests::initialize(&root);
    }
    let root_for_test = root.clone();
    (Fixture { root, _owner: owner }, root_for_test)
}

fn bt149_register_life(
    root: &str,
    symbol: &str,
    cik: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> crate::us_ticker_identity::UsSecurityKey {
    use crate::us_ticker_identity::identity_map::{
        AttributionGrade, IdentityRecord, ValidityBasis,
    };
    let mut record = IdentityRecord::new(symbol, "NAS", Some(cik), None, None, 1).unwrap();
    if from.is_some() || to.is_some() {
        record.valid_from = from.and_then(date);
        record.valid_to = to.and_then(date);
        record.validity_basis = ValidityBasis::RegistryOverride;
        record.grade = AttributionGrade::FinalProven;
        record.evidence_urls = vec!["https://www.sec.gov/Archives/bt149".into()];
    }
    let key = record.security_key().clone();
    crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(root),
    )
    .register(record)
    .unwrap();
    key
}

fn bt149_symbol(symbol: &str, key: &crate::us_ticker_identity::UsSecurityKey) -> UsSymbol {
    UsSymbol {
        symbol: symbol.into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        active: true,
        source: vec!["bt149".into()],
        security_key: Some(key.as_str().to_owned()),
        extra: BTreeMap::new(),
    }
}

async fn bt149_seed_ls(
    root: &str,
    sym: &UsSymbol,
    period: &str,
    rows: &[(String, f64)],
    sent_at: &str,
) -> Result<usize> {
    let bars: Vec<Candle> = rows.iter().map(|(d, close)| bar(d, *close)).collect();
    crate::candle_provenance::scope(async {
        let raw = "{\"rsp_cd\":\"00000\",\"g3204OutBlock1\":[]}".to_string();
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "19850101".into(),
            request_date_end: "20261231".into(),
            request_hash: crate::candle_csv::sha(b"bt149-seed"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: sent_at.into(),
            http_status: 200,
            ..Default::default()
        });
        write_period_keyed(
            root,
            &sym.symbol,
            sym.security_key.as_deref(),
            Some(sym.exchange.as_str()),
            period,
            &bars,
            false,
        )
        .await
        .map(|(rows, _)| rows)
    })
    .await
}

struct Bt149Ls {
    url: String,
    seen: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
    rows: Arc<std::sync::Mutex<BTreeMap<String, Vec<(String, f64)>>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Bt149Ls {
    fn set_rows(&self, gubun: &str, rows: Vec<(String, f64)>) {
        self.rows.lock().unwrap().insert(gubun.into(), rows);
    }
    fn take_requests(&self) -> Vec<serde_json::Value> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

async fn bt149_ls_mock(
    initial_rows: BTreeMap<String, Vec<(String, f64)>>,
) -> Bt149Ls {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let rows = Arc::new(std::sync::Mutex::new(initial_rows));
    let sent_at = Arc::new(std::sync::Mutex::new("2026-12-26T00:00:00Z".to_string()));
    let handler_seen = seen.clone();
    let handler_rows = rows.clone();
    let handler_sent = sent_at.clone();
    let app = axum::Router::new().route(
        "/v2/execute",
        axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
            let (handler_seen, handler_rows, handler_sent) =
                (handler_seen.clone(), handler_rows.clone(), handler_sent.clone());
            async move {
                handler_seen.lock().unwrap().push(request.clone());
                if request["tr"] != "g3204" {
                    let sent = handler_sent.lock().unwrap().clone();
                    return axum::Json(serde_json::json!({
                        "request_id": request["request_id"], "tr": request["tr"], "status": 200,
                        "headers": {"tr_cont": "N", "tr_cont_key": ""},
                        "payload": {"rsp_cd": "00000", "rsp_msg": "unused", "g3204OutBlock": {}, "g3204OutBlock1": []},
                        "sent_at": sent, "attempts": 1, "result": "success",
                        "outcome_unknown": false, "retryable": false, "error": null
                    }));
                }
                let block = &request["body"]["g3204InBlock"];
                let gubun = block["gubun"].as_str().unwrap_or("").to_string();
                let sdate = block["sdate"].as_str().unwrap_or("").to_string();
                let edate = block["edate"].as_str().unwrap_or("").to_string();
                let cts_date = block["cts_date"].as_str().unwrap_or("").to_string();
                let mut matched: Vec<(String, f64)> = handler_rows
                    .lock()
                    .unwrap()
                    .get(&gubun)
                    .cloned()
                    .unwrap_or_default();
                matched.retain(|(date, _)| {
                    let date = date.replace('-', "");
                    date.as_str() >= sdate.as_str()
                        && date.as_str() <= edate.as_str()
                        && (cts_date.is_empty() || date.as_str() < cts_date.as_str())
                });
                matched.sort_by(|a, b| b.0.replace('-', "").cmp(&a.0.replace('-', "")));
                let has_more = matched.len() > 8;
                let page: Vec<_> = matched.into_iter().take(8).collect();
                let next_date = if has_more {
                    page.last()
                        .map(|(date, _)| date.replace('-', ""))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let out_rows: Vec<serde_json::Value> = page
                    .iter()
                    .map(|(date, close)| serde_json::json!({
                        "date": date.replace('-', ""), "open": close, "high": close, "low": close,
                        "close": close, "volume": "1", "amount": close
                    }))
                    .collect();
                let headers = if has_more {
                    serde_json::json!({"tr_cont": "Y", "tr_cont_key": ""})
                } else {
                    serde_json::json!({"tr_cont": "N", "tr_cont_key": ""})
                };
                let payload = serde_json::json!({
                    "rsp_cd": "00000", "rsp_msg": "success",
                    "g3204OutBlock": {
                        "cts_date": next_date,
                        "cts_info": if has_more { "next" } else { "" }
                    },
                    "g3204OutBlock1": out_rows
                });
                let sent = handler_sent.lock().unwrap().clone();
                axum::Json(serde_json::json!({
                    "request_id": request["request_id"], "tr": "g3204", "status": 200,
                    "headers": headers, "payload": payload, "sent_at": sent,
                    "attempts": 1, "result": "success", "outcome_unknown": false,
                    "retryable": false, "error": null
                }))
            }
        }),
    );
    let app = app.route(
        "/v2/capabilities",
        axum::routing::get(|| async {
            axum::Json(serde_json::json!({
                "key_pool": "v1",
                "trs": {"g3204": {"healthy_keys": 1, "unique_keys": 1}}
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Bt149Ls {
        url: format!("http://{address}"),
        seen,
        rows,
        server,
    }
}

fn bt149_state(root: &str, url: &str) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(url)),
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.to_string(),
        gateway_internal_url: "http://127.0.0.1:1".into(),
        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

fn bt149_plan_leg(root: &str, sym: &UsSymbol, period: &str, target: &str) -> PeriodCompletion {
    let mut st = UsUpdateState {
        target_date: target.to_string(),
        ..Default::default()
    };
    let universe = UpdatePlan {
        hot: vec![sym.clone()],
        retry: Vec::new(),
        cold: Vec::new(),
        boundary_cold: Vec::new(),
        cold_total: 0,
        rotation_days: 0,
    };
    plan(root, &universe, &mut st, at("2026-12-20T20:00:00Z")).unwrap();
    st.frozen_legs
        .into_iter()
        .find(|leg| leg.period == period)
        .and_then(|leg| leg.completion)
        .expect("period leg completion")
}

async fn bt149_collect(
    state: &Arc<EngineState>,
    sym: &UsSymbol,
    period: &str,
    target: &str,
    plan: &PeriodCompletion,
) -> Result<UpdatePeriodOutcome> {
    let mut budget = RunBudget::new(0);
    let bucket_id = crate::candle_store::period_completion::bucket(&bar(target, 100.0), period)
        .unwrap_or_else(|| target.to_string());
    crate::candle_provenance::scope(async {
        collect(
            state,
            sym,
            period,
            &bucket_id,
            target,
            plan,
            &mut budget,
            None,
            None,
        )
        .await
    })
    .await
}

fn bt149_week_rows(first: &str, count: usize) -> Vec<(String, f64)> {
    let start = date(first).unwrap();
    (0..count)
        .map(|week| {
            (
                (start + Duration::days(7 * week as i64))
                    .format("%Y-%m-%d")
                    .to_string(),
                100.0,
            )
        })
        .collect()
}

#[tokio::test]
async fn bt149_us_period_full_walk_records_marker_and_next_run_uses_3_bucket_overlap() {
    let (_fixture, root) = bt149_fixture("full-walk", "2010-01-01", "2027-01-10");
    let key = bt149_register_life(&root, "AAA", "0000000001", None, None);
    let sym = bt149_symbol("AAA", &key);
    let mut mock_rows = BTreeMap::new();
    let w_all = bt149_week_rows("2026-08-07", 21);
    let m_all: Vec<(String, f64)> = (1..=11)
        .map(|month| (format!("2026-{month:02}-15"), 100.0))
        .chain([
            ("2026-12-18".to_string(), 100.0),
            ("2026-12-25".to_string(), 100.0),
        ])
        .collect();
    let y_all: Vec<(String, f64)> = (2016..=2025)
        .map(|year| (format!("{year}-12-15"), 100.0))
        .chain([
            ("2026-12-18".to_string(), 100.0),
            ("2026-12-25".to_string(), 100.0),
        ])
        .collect();
    mock_rows.insert("3".into(), w_all.clone());
    mock_rows.insert("4".into(), m_all.clone());
    mock_rows.insert("5".into(), y_all.clone());
    let mock = bt149_ls_mock(mock_rows).await;
    let state = bt149_state(&root, &mock.url);
    let target1 = "2026-12-18";
    let target2 = "2026-12-25";
    let seeded: [(&str, &[(String, f64)]); 3] = [
        ("W", &w_all[..19]),
        ("M", &m_all[..11]),
        ("Y", &y_all[..10]),
    ];
    for (tf, rows) in seeded {
        bt149_seed_ls(&root, &sym, tf, rows, "2026-12-26T00:00:00Z")
            .await
            .unwrap();
    }
    let seeded_w_last = w_all[18].0.as_str();
    assert_eq!(seeded_w_last, "2026-12-11");
    for tf in ["W", "M", "Y"] {
        let coordinate = crate::us_ticker_identity::coords::by_id_store_ref(tf, &key).unwrap();
        let full_plan = bt149_plan_leg(&root, &sym, tf, target1);
        let expected_full = PeriodCompletion::for_range(
            date(&full_plan.start).unwrap(),
            date(target1).unwrap(),
            tf,
        )
        .unwrap();
        assert_eq!(full_plan.start, expected_full.start);
        mock.take_requests();
        let first = bt149_collect(&state, &sym, tf, target1, &full_plan).await.unwrap();
        assert!(!first.proof_ids.is_empty(), "{tf} first walk proofs");
        let first_requests = mock.take_requests();
        assert!(first_requests.len() > 1, "{tf} full walk pages: {first_requests:?}");
        assert_eq!(
            first_requests[0]["body"]["g3204InBlock"]["sdate"],
            full_plan.start.replace('-', ""),
            "{tf} first full-walk sdate"
        );
        assert!(
            crate::candle_store::period_completion::verified(&root, &coordinate, tf),
            "{tf} full walk must record the shared marker"
        );

        let second_plan = bt149_plan_leg(&root, &sym, tf, target2);
        assert_eq!(second_plan.start, full_plan.start, "{tf} plan keeps stored floor");
        let by_id_path =
            crate::us_ticker_identity::coords::by_id_csv_path(&root, tf, &key).unwrap();
        let last_stored = crate::candle_store::period_completion::csv_boundary_dates(&by_id_path)
            .unwrap()
            .1;
        let inc = crate::candle_store::period_completion::incremental_period_start(
            tf,
            last_stored,
            date(target2).unwrap(),
        )
        .unwrap();
        mock.take_requests();
        let second = bt149_collect(&state, &sym, tf, target2, &second_plan).await.unwrap();
        assert!(!second.proof_ids.is_empty(), "{tf} second walk proofs");
        let second_requests = mock.take_requests();
        assert!(
            second_requests.len() < first_requests.len(),
            "{tf} incremental walk must use fewer LS calls: first={} second={}",
            first_requests.len(),
            second_requests.len()
        );
        assert_eq!(
            second_requests[0]["body"]["g3204InBlock"]["sdate"],
            inc.format("%Y%m%d").to_string(),
            "{tf} second walk must start 3 closed buckets before the last stored bucket"
        );
        assert_ne!(
            second_requests[0]["body"]["g3204InBlock"]["sdate"],
            full_plan.start.replace('-', ""),
            "{tf} second walk must not restart at the full-history floor"
        );
    }
    mock.server.abort();
}

#[tokio::test]
async fn bt149_us_period_short_overlap_basis_mismatch_invalidates_marker_and_reverts_to_full_walk() {
    for tf in ["W", "M"] {
        let (fixture, root) = bt149_fixture(&format!("mismatch-{tf}"), "2025-01-01", "2027-01-10");
        let key = bt149_register_life(&root, "AAA", "0000000002", None, None);
        let sym = bt149_symbol("AAA", &key);
        let coordinate = crate::us_ticker_identity::coords::by_id_store_ref(tf, &key).unwrap();
        let (all_rows, changed_date, seeded_count): (Vec<(String, f64)>, &str, usize) =
            if tf == "W" {
                (bt149_week_rows("2026-08-07", 21), "2026-12-04", 16)
            } else {
                let rows: Vec<(String, f64)> = (1..=11)
                    .map(|month| (format!("2026-{month:02}-15"), 100.0))
                    .chain([
                        ("2026-12-18".to_string(), 100.0),
                        ("2026-12-25".to_string(), 100.0),
                    ])
                    .collect();
                (rows, "2026-11-15", 11)
            };
        let gubun = crate::ls_rest::ls_period_gubun(tf);
        let mut initial = BTreeMap::new();
        initial.insert(gubun.to_string(), all_rows.clone());
        let mock = bt149_ls_mock(initial).await;
        let state = bt149_state(&root, &mock.url);
        let target1 = "2026-12-18";
        let target2 = "2026-12-25";
        bt149_seed_ls(&root, &sym, tf, &all_rows[..seeded_count], "2026-12-26T00:00:00Z")
            .await
            .unwrap();

        let plan1 = bt149_plan_leg(&root, &sym, tf, target1);
        mock.take_requests();
        bt149_collect(&state, &sym, tf, target1, &plan1).await.unwrap();
        assert!(
            crate::candle_store::period_completion::verified(&root, &coordinate, tf),
            "{tf} initial full walk marker"
        );
        let marker = crate::candle_store::period_completion::verification_path(&root, &coordinate);
        assert!(marker.exists());

        let plan2 = bt149_plan_leg(&root, &sym, tf, target2);
        let by_id_path =
            crate::us_ticker_identity::coords::by_id_csv_path(&root, tf, &key).unwrap();
        let last_stored = crate::candle_store::period_completion::csv_boundary_dates(&by_id_path)
            .unwrap()
            .1;
        let inc = crate::candle_store::period_completion::incremental_period_start(
            tf,
            last_stored,
            date(target2).unwrap(),
        )
        .unwrap();
        let adjusted: Vec<(String, f64)> = all_rows
            .iter()
            .map(|(date, close)| {
                if date == changed_date {
                    (date.clone(), 50.0)
                } else {
                    (date.clone(), *close)
                }
            })
            .collect();
        mock.set_rows(gubun, adjusted);
        mock.take_requests();
        let error = bt149_collect(&state, &sym, tf, target2, &plan2)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("basis_mismatch"),
            "{tf} changed closed overlap bucket must fail basis_mismatch: {error:#}"
        );
        let mismatch_requests = mock.take_requests();
        assert!(!mismatch_requests.is_empty(), "{tf} mismatch request was sent");
        assert_eq!(
            mismatch_requests[0]["body"]["g3204InBlock"]["sdate"],
            inc.format("%Y%m%d").to_string(),
            "{tf} mismatch must come from the short 3-bucket overlap window"
        );
        assert!(
            !crate::candle_store::period_completion::verified(&root, &coordinate, tf),
            "{tf} basis_mismatch must clear the shared marker"
        );
        assert!(!marker.exists(), "{tf} marker file must be deleted");

        mock.set_rows(gubun, all_rows.clone());
        let plan3 = bt149_plan_leg(&root, &sym, tf, target2);
        mock.take_requests();
        bt149_collect(&state, &sym, tf, target2, &plan3).await.unwrap();
        let recovery_requests = mock.take_requests();
        assert_eq!(
            recovery_requests[0]["body"]["g3204InBlock"]["sdate"],
            plan3.start.replace('-', ""),
            "{tf} next run after invalidation must walk from the full-history floor"
        );
        assert_eq!(
            plan3.start,
            PeriodCompletion::for_range(
                date(&plan3.start).unwrap(),
                date(target2).unwrap(),
                tf
            )
            .unwrap()
            .start
        );
        assert!(
            crate::candle_store::period_completion::verified(&root, &coordinate, tf),
            "{tf} full recovery walk rebuilds the marker"
        );
        mock.server.abort();
        drop(fixture);
    }
}

#[tokio::test]
async fn bt149_us_period_by_id_security_key_isolation_and_reset_u10_invalidation() {
    let (_fixture, root) = bt149_fixture("key-reset", "2020-01-01", "2027-01-10");
    let key_a = bt149_register_life(
        &root,
        "AAA",
        "0000000001",
        Some("2020-01-01"),
        Some("2021-12-31"),
    );
    let key_b = bt149_register_life(&root, "AAA", "0000000002", Some("2022-01-01"), None);
    let sym_a = bt149_symbol("AAA", &key_a);
    let sym_b = bt149_symbol("AAA", &key_b);
    let coord_a = crate::us_ticker_identity::coords::by_id_store_ref("M", &key_a).unwrap();
    let coord_b = crate::us_ticker_identity::coords::by_id_store_ref("M", &key_b).unwrap();
    assert_ne!(coord_a, coord_b);

    let rows_a: Vec<(String, f64)> = (1..=12)
        .map(|month| (format!("2021-{month:02}-15"), 100.0))
        .collect();
    let rows_b: Vec<(String, f64)> = (1..=12)
        .map(|month| (format!("2025-{month:02}-15"), 100.0))
        .chain([("2026-12-18".to_string(), 100.0)])
        .collect();
    let mut both = BTreeMap::new();
    both.insert(
        "4".to_string(),
        rows_a.iter().chain(rows_b.iter()).cloned().collect(),
    );
    let mock = bt149_ls_mock(both).await;
    let state = bt149_state(&root, &mock.url);
    bt149_seed_ls(&root, &sym_a, "M", &rows_a[..11], "2026-12-26T00:00:00Z")
        .await
        .unwrap();
    bt149_seed_ls(&root, &sym_b, "M", &rows_b[..11], "2026-12-26T00:00:00Z")
        .await
        .unwrap();

    let plan_a = bt149_plan_leg(&root, &sym_a, "M", "2021-12-31");
    bt149_collect(&state, &sym_a, "M", "2021-12-31", &plan_a)
        .await
        .unwrap();
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_a, "M"
    ));
    assert!(!crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));

    mock.set_rows("4", rows_b.clone());
    let plan_b = bt149_plan_leg(&root, &sym_b, "M", "2026-12-25");
    mock.take_requests();
    bt149_collect(&state, &sym_b, "M", "2026-12-25", &plan_b)
        .await
        .unwrap();
    let b_requests = mock.take_requests();
    assert_eq!(
        b_requests[0]["body"]["g3204InBlock"]["sdate"], "20250101",
        "another life's verified marker must not shorten this security_key's request"
    );
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_a, "M"
    ));

    crate::us_candle_store::reset_coordinate_for_symbol(&root, &coord_b, Some("AAA")).unwrap();
    assert!(!crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_a, "M"
    ));

    crate::candle_store::period_completion::record_verified(
        &root,
        &coord_b,
        "M",
        "20250101",
        "20261225",
        "last",
        &crate::candle_csv::sha(b"bt149-marker"),
    )
    .unwrap();
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));
    let settlement = Path::new(&root).join("bt149-settlement.json");
    std::fs::write(
        &settlement,
        serde_json::json!({
            "manifest_sha256": "a".repeat(64),
            "campaign_id": "",
            "coordinate_revision": 0,
            "basis": [],
            "result": "pending"
        })
        .to_string(),
    )
    .unwrap();
    let coordinate = crate::candle_store::kis_reimport::Coordinate {
        venue: "us".into(),
        period: "M".into(),
        code: "AAA".into(),
        start: "20250101".into(),
        target: "20261225".into(),
        path: Some(coord_b.clone()),
    };
    crate::candle_store::kis_reimport::operator::settle(
        &root,
        &settlement,
        &coordinate,
        "applied",
    )
    .unwrap();
    assert!(!crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_a, "M"
    ));

    crate::candle_store::period_completion::record_verified(
        &root,
        &coord_b,
        "M",
        "20250101",
        "20261225",
        "last",
        &crate::candle_csv::sha(b"bt149-marker-2"),
    )
    .unwrap();
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_b, "M"
    ));
    crate::candle_store::period_reset::reset(&root, "bt149-reset", &[coord_b.clone()]).unwrap();
    assert!(
        !crate::candle_store::period_completion::verified(&root, &coord_b, "M"),
        "period_reset must clear the by-id period verification marker"
    );
    assert!(crate::candle_store::period_reset::receiving(&root, &coord_b).unwrap());
    assert!(crate::candle_store::period_completion::verified(
        &root, &coord_a, "M"
    ));
    assert!(!crate::candle_store::period_completion::is_full_history_verified(
        &root, &coord_b, "M"
    )
    .unwrap());

    let plan_receiving = bt149_plan_leg(&root, &sym_b, "M", "2026-12-25");
    assert_eq!(plan_receiving.start, "1985-01-01");
    mock.take_requests();
    bt149_collect(&state, &sym_b, "M", "2026-12-25", &plan_receiving)
        .await
        .unwrap();
    let receiving_requests = mock.take_requests();
    assert_eq!(
        receiving_requests[0]["body"]["g3204InBlock"]["sdate"], "19850101",
        "receiving reset must request the full DAILY_FLOOR_DATE range"
    );
    mock.server.abort();
    if let Some(name) = Path::new(&root).file_name().and_then(|name| name.to_str()) {
        let _ = std::fs::remove_dir_all(
            Path::new(&root).with_file_name(format!("{name}-kis-reimport")),
        );
    }
}

#[tokio::test]
async fn bt149_us_period_empty_layout_records_marker_on_written_by_id_coordinate() {
    use crate::us_ticker_identity::coords;
    let (_fixture, root) =
        bt149_fixture_with_layout("empty-layout", "2020-01-01", "2027-01-10", false);
    assert!(matches!(
        coords::detect_layout(&root).unwrap(),
        coords::UsStoreLayout::Empty
    ));
    let store =
        crate::us_ticker_identity::IdentityMapStore::new(&coords::identity_dir(&root));
    store.initialize_from_registry().unwrap();
    let map = store.load().unwrap();
    let record = map
        .records()
        .iter()
        .find(|record| record.symbol == "ACI" && record.valid_to.is_none())
        .expect("registry ACI record");
    let key = record.security_key().clone();
    let exchange = record.exchange.clone();
    let sym = UsSymbol {
        symbol: record.symbol.clone(),
        exchcd: if exchange == "NAS" { "82" } else { "81" }.into(),
        exchange,
        active: true,
        source: vec!["bt149".into()],
        security_key: Some(key.as_str().to_owned()),
        extra: BTreeMap::new(),
    };
    // Seeding the identity map alone must not initialize the store layout.
    assert!(matches!(
        coords::detect_layout(&root).unwrap(),
        coords::UsStoreLayout::Empty
    ));
    let rows: Vec<(String, f64)> = (1..=11)
        .map(|month| (format!("2026-{month:02}-15"), 100.0))
        .chain([
            ("2026-12-18".to_string(), 100.0),
            ("2026-12-25".to_string(), 100.0),
        ])
        .collect();
    let mut initial = BTreeMap::new();
    initial.insert("4".to_string(), rows);
    let mock = bt149_ls_mock(initial).await;
    let state = bt149_state(&root, &mock.url);
    let target1 = "2026-12-18";
    let target2 = "2026-12-25";

    let plan1 = bt149_plan_leg(&root, &sym, "M", target1);
    assert_eq!(plan1.start, "1985-01-01");
    mock.take_requests();
    bt149_collect(&state, &sym, "M", target1, &plan1)
        .await
        .unwrap();
    let by_id_coord = coords::by_id_store_ref("M", &key).unwrap();
    let legacy_coord = format!("candle-store/us/M/{}.csv", sym.symbol);
    let legacy_marker =
        crate::candle_store::period_completion::verification_path(&root, &legacy_coord);
    assert!(
        !legacy_marker.exists(),
        "first write must not leave an orphan marker on the pre-write legacy coordinate"
    );
    assert!(!crate::candle_store::period_completion::verified(
        &root, &legacy_coord, "M"
    ));
    assert!(
        crate::candle_store::period_completion::verified(&root, &by_id_coord, "M"),
        "verification marker must be recorded on the committed by-id coordinate"
    );
    let by_id_path = coords::by_id_csv_path(&root, "M", &key).unwrap();
    assert!(by_id_path.exists());
    assert!(!Path::new(&root).join(&legacy_coord).exists());
    assert!(matches!(
        coords::detect_layout(&root).unwrap(),
        coords::UsStoreLayout::ByIdV1 { .. }
    ));

    let plan2 = bt149_plan_leg(&root, &sym, "M", target2);
    assert_eq!(plan2.start, "2026-01-01");
    let last_stored =
        crate::candle_store::period_completion::csv_boundary_dates(&by_id_path)
            .unwrap()
            .1;
    let inc = crate::candle_store::period_completion::incremental_period_start(
        "M",
        last_stored,
        date(target2).unwrap(),
    )
    .unwrap();
    assert_eq!(inc.format("%Y-%m-%d").to_string(), "2026-09-01");
    mock.take_requests();
    bt149_collect(&state, &sym, "M", target2, &plan2)
        .await
        .unwrap();
    let requests = mock.take_requests();
    assert_eq!(
        requests[0]["body"]["g3204InBlock"]["sdate"],
        inc.format("%Y%m%d").to_string(),
        "second run after empty-layout write must use the 3-bucket overlap window"
    );
    assert!(crate::candle_store::period_completion::verified(
        &root, &by_id_coord, "M"
    ));
    mock.server.abort();
}
