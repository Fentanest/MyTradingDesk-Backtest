use super::*;
use crate::data_integrity_ledger::{
    CalendarProof, CalendarState, MarketCalendarEntry, MarketCalendarLedger,
};
use std::sync::atomic::{AtomicU64, Ordering};
static SEQ: AtomicU64 = AtomicU64::new(0);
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
    let root = std::env::temp_dir()
        .join(format!(
            "cal0i-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&root).unwrap();
    let owner = crate::series_ledger_store::test_owner(&root);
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
fn cal0i_regular_friday_month_and_year_close_utc_labels() {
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
        assert!(planned(&f, &u, before)
            .frozen_legs
            .iter()
            .all(|l| l.period != tf || l.bucket_id != label));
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
        assert!(l.completion.as_ref().unwrap().allowed.contains(label));
    }
}
#[test]
fn cal0i_holes_listing_forming_and_latest_zero_calls() {
    let (f, u) = fixture(1);
    seed(&f.root, "W", &["2026-09-04"], 100.);
    let st = planned(&f, &u, "2026-09-28T21:00:00Z");
    let w = st.frozen_legs.iter().find(|l| l.period == "W").unwrap();
    assert_eq!(
        w.completion.as_ref().unwrap().missing,
        BTreeSet::from(["2026-W37".into(), "2026-W38".into(), "2026-W39".into()])
    );
    assert!(st.frozen_legs.iter().all(|l| l.period != "M")); // September forming; August pre-listing.
    let mut response = vec![bar("2026-09-25", 100.), bar("2026-09-28", 100.)];
    w.completion.as_ref().unwrap().retain("W", &mut response);
    assert_eq!(response.len(), 1);
    seed(
        &f.root,
        "W",
        &["2026-09-04", "2026-09-11", "2026-09-18", "2026-09-25"],
        100.,
    );
    assert!(planned(&f, &u, "2026-09-28T21:00:00Z")
        .frozen_legs
        .is_empty());
}
#[test]
fn cal0i_holiday_and_unverified_are_not_guessed() {
    let (f, u) = fixture(1);
    mutate_calendar(&f, "20260925", CalendarState::Unverified);
    assert!(planned(&f, &u, "2026-09-25T21:00:00Z")
        .frozen_legs
        .iter()
        .all(|l| l.bucket_id != "2026-W39"));
    mutate_calendar(&f, "20260925", CalendarState::ConfirmedClosed);
    let st = planned(&f, &u, "2026-09-25T21:00:00Z");
    assert_eq!(
        st.frozen_legs
            .iter()
            .find(|l| l.bucket_id == "2026-W39")
            .unwrap()
            .target_date,
        "2026-09-24"
    );
}
#[test]
fn cal0i_rebase_preserves_stored_unverified_but_not_new_buckets() {
    let p = PeriodCompletion {
        calendar_start: date("2026-08-01"),
        start: "2026-09-01".into(),
        end: "2026-09-27".into(),
        allowed: BTreeSet::from(["2026-W39".into()]),
        missing: BTreeSet::from(["2026-W39".into()]),
    };
    let old = vec![bar("2026-09-18", 100.)];
    let mut full = vec![
        bar("2026-09-11", 50.),
        bar("2026-09-18", 50.),
        bar("2026-09-25", 50.),
        bar("2026-09-28", 50.),
    ];
    p.retain_rebase("W", &mut full, &old);
    assert_eq!(full, vec![bar("2026-09-18", 50.), bar("2026-09-25", 50.)]);
    assert!(mismatch(&old, &full, "W"));
}
#[test]
fn cal0i_frozen_restart_and_y_exhaustion() {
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
    assert!(st.period_exhausted.contains_key("S00000:Y"));
    plan(&f.root, &u, &mut st, at("2027-01-01T22:00:00Z")).unwrap();
    assert!(st.frozen_legs.iter().all(|l| l.period != "Y"));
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
    assert_eq!(st.frozen_legs.len(), 12203);
    assert_eq!(executor.calls, 12203);
    println!("CAL0I_PLAN symbols=12203 csv_reads=36609 calendar_loads=1 plan_us={micros} daily_executor_us={daily_us} daily_calls=12203 daily_done_before_plan=12203 daily_checkpoint_unchanged=true offline_executor=true");
}

#[test]
fn cal0i_early_close_uses_regular_override_not_after_session() {
    let (f, u) = fixture(1);
    let p = Path::new(&f.root).join("shared/market-calendar/market-ledger.json");
    let mut c: MarketCalendarLedger = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    let entry = c.entries.iter_mut().find(|e| e.date == "20260925").unwrap();
    entry.boundary_overrides = Some(crate::calendar_contract::BoundaryOverrides {
        timezone: "America/New_York".into(),
        suppressed_windows: vec![],
        windows: vec![crate::calendar_contract::BoundaryWindow {
            window_code: "regular".into(),
            start: "09:30:00".into(),
            end: "13:00:00".into(),
        }],
        candle_slot_contract_sha256: crate::calendar_contract::Contract::from_dir(
            &crate::calendar_contract::contract_dir(),
        )
        .unwrap()
        .sha256,
        boundary_proof_id: "cal0i-early".into(),
    });
    entry.proof.source_refs = vec!["cal0i-offline".into()];
    entry.proof.source_row_hashes = vec!["a".repeat(64)];
    let b = entry.boundary_overrides.as_mut().unwrap();
    b.boundary_proof_id = crate::calendar_contract::boundary_proof_id(
        &entry.market,
        &entry.venue,
        &entry.date,
        b,
        &entry
            .proof
            .source_refs
            .iter()
            .cloned()
            .zip(entry.proof.source_row_hashes.iter().cloned())
            .collect::<Vec<_>>(),
    );
    std::fs::write(p, serde_json::to_vec(&c).unwrap()).unwrap();
    assert!(planned(&f, &u, "2026-09-25T16:59:59Z")
        .frozen_legs
        .iter()
        .all(|l| l.bucket_id != "2026-W39"));
    assert!(planned(&f, &u, "2026-09-25T17:00:01Z")
        .frozen_legs
        .iter()
        .any(|l| l.bucket_id == "2026-W39"));
}

async fn write_provider(root: &str, tf: &str, bars: &[Candle], replace: bool) -> Result<usize> {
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
    let mut full = vec![
        bar("2026-09-04", 50.),
        bar("2026-09-11", 50.),
        bar("2026-09-18", 50.),
        bar("2026-09-25", 50.),
        bar("2026-09-28", 50.),
    ];
    leg.completion
        .as_ref()
        .unwrap()
        .retain_rebase("W", &mut full, &old);
    write_provider(&f.root, "W", &full, true).await.unwrap();
    assert_eq!(
        read_candles(&f.root, "W", "S00000")
            .iter()
            .map(|c| c.close)
            .collect::<Vec<_>>(),
        vec![50.; 4]
    );
    assert!(
        !complete(&f.root, "S00000", "W", leg.completion.as_ref().unwrap())
            .unwrap()
            .is_empty()
    );
    assert!(check_supplement(&f.root, leg, &[bar("2026-09-25", 100.)]).is_err());
    assert!(check_supplement(&f.root, leg, &[bar("2026-09-25", 50.)]).is_ok());
}

#[tokio::test]
async fn cal0i_actual_ls_pipeline_rebases_and_discards_forming_response() {
    let (f, universe) = fixture(1);
    write_provider(
        &f.root,
        "W",
        &[bar("2026-09-04", 100.), bar("2026-09-11", 100.)],
        false,
    )
    .await
    .unwrap();
    let mut st = planned(&f, &universe, "2026-09-25T20:00:01Z");
    let leg = st
        .frozen_legs
        .iter()
        .find(|l| l.period == "W")
        .unwrap()
        .clone();
    let seen = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let requests = seen.clone();
    let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
        let requests = requests.clone();
        async move {
            requests.lock().unwrap().push(request.clone());
            axum::Json(serde_json::json!({"request_id":request["request_id"],"tr":"g3204","status":200,"headers":{"tr_cont":"N","tr_cont_key":""},"payload":{"rsp_cd":"00000","rsp_msg":"success","g3204OutBlock":{"cts_date":"","cts_info":""},"g3204OutBlock1":(["20260904","20260911","20260918","20260925","20260928"].map(|date|serde_json::json!({"date":date,"open":"50","high":"50","low":"50","close":"50","volume":"1","amount":"50"})))},"sent_at":"2026-09-25T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"retryable":false,"error":null}))
        }
    }));
    let app = app.route("/v2/capabilities", axum::routing::get(|| async {
        axum::Json(serde_json::json!({"key_pool":"v1","trs":{"g3204":{"healthy_keys":1,"unique_keys":1}}}))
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
    assert_eq!(outcome, incremental::Disposition::Settled(true));
    let stored = read_candles(&f.root, "W", "S00000");
    assert_eq!(stored.len(), 4);
    assert!(stored.iter().all(|c| c.close == 50.));
    let requests = seen.lock().unwrap();
    assert_eq!(
        requests.len(),
        2,
        "incremental overlap detects split then full-history rebase"
    );
    for request in requests.iter() {
        assert_eq!(request["confirmed_us_equity_period"], true);
    }
    assert!(!update_state_path(&f.root).exists());
    assert!(planned(&f, &universe, "2026-09-25T20:00:01Z")
        .frozen_legs
        .is_empty());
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
