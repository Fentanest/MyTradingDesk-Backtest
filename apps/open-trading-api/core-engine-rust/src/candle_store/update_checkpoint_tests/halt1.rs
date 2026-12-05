use super::*;

#[tokio::test]
async fn halt1_continuing_halt_settles_after_primary_and_survives_restart() {
    let owned_dir = temp_data_root("halt1-red");
    let owned = owned_dir.as_str().to_owned();
    let root = owned.as_str();
    let _owner = crate::series_ledger_store::test_owner(root);
    let task = UpdateTask {
        key: "krx:006380:D".into(),
        venue: "krx".into(),
        code: "006380".into(),
        period: "D".into(),
        catch_up: None,
    };
    let mut p: UpdateProgress = serde_json::from_value(serde_json::json!({
        "campaign_id":"halt-fixture", "target_date":"2026-09-04",
        "halt": {"source":"ls", "reason":"healthy_ls_preferred", "date":"2026-09-04", "complete":true,
          "proof_ids":["fixture-proof"], "entries":{"006380":{"start":"2026-01-01","end":null}}}
    })).unwrap();
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &[task.clone()]).unwrap();
    parallel_update::migrate(&mut p, &[task.clone()], 0);
    let mut e = FixtureExecutor::default();
    e.missing_target.insert(task.key.clone());
    for _ in 0..2 {
        e.push(
            &task.key,
            UpdateProvider::Kis,
            Err(fixture_error(
                UpdateErrorKind::Deterministic,
                "provider_empty",
                "no today candle",
            )),
        );
    }
    e.push(
        &task.key,
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Deterministic,
            "basis_mismatch",
            "legacy basis unproved",
        )),
    );
    run_one_update_task(
        root,
        &mut p,
        &task,
        &mut e,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!(
        p.coordinates[&coordinate_id(&p, &task)].coverage_state,
        UpdateCoverageState::NotExpected
    );
    assert_eq!(e.calls, ["krx:006380:D:kis"]);
    assert_eq!(p.coordinates[&coordinate_id(&p, &task)].ls_attempts, 0);
    assert_eq!(p.coordinates[&coordinate_id(&p, &task)].kis_attempts, 1);
    save_update_progress(root, &p).unwrap();
    let loaded = parallel_update::load(root).unwrap();
    assert_eq!(
        loaded.coordinates[&coordinate_id(&loaded, &task)].coverage_state,
        UpdateCoverageState::NotExpected
    );
}

#[test]
fn halt1_source_selection_and_interval_boundaries() {
    assert_eq!(halt::select(1, false).0, "ls");
    assert_eq!(halt::select(0, true).0, "kis");
    assert_eq!(halt::select(2, true).0, "ls");
    assert_eq!(halt::select(0, false).0, "none");
    let mut s = snapshot("ls");
    assert_eq!(halt::ls_check(&s, "006380").status, "halted");
    s.entries.get_mut("006380").unwrap().start = "2026-09-05".into();
    assert_eq!(halt::ls_check(&s, "006380").status, "not_halted");
    s.entries.get_mut("006380").unwrap().start = "2026-01-01".into();
    s.entries.get_mut("006380").unwrap().end = Some("2026-09-04".into());
    assert_eq!(halt::ls_check(&s, "006380").status, "not_halted");
    s.complete = false;
    assert_eq!(halt::ls_check(&s, "006380").status, "unverified");
}

#[test]
fn halt1_kis_status_58_temporary_liquidation_and_invalid() {
    for (code, temp, sltr, want) in [
        ("58", "N", "N", "halted"),
        ("00", "Y", "N", "halted"),
        ("55", "N", "Y", "liquidation"),
        ("58", "N", "Y", "halted"),
        ("00", "N", "N", "not_halted"),
    ] {
        let p = serde_json::json!({"rt_cd":"0","output":{"iscd_stat_cls_code":code,"temp_stop_yn":temp,"sltr_yn":sltr}});
        assert_eq!(halt::kis_check(&p).unwrap(), want);
    }
    for p in [
        serde_json::json!({}),
        serde_json::json!({"rt_cd":"1"}),
        serde_json::json!({"rt_cd":"0","output":{"iscd_stat_cls_code":"58","temp_stop_yn":"?","sltr_yn":"N"}}),
    ] {
        assert!(halt::kis_check(&p).is_err());
    }
}

fn snapshot(source: &str) -> halt::Snapshot {
    serde_json::from_value(
        serde_json::json!({"source":source,"reason":"fixture","date":"2026-09-04","complete":true,
        "proof_ids":["fixture-proof"], "entries":{"006380":{"start":"2026-01-01","end":null}}}),
    )
    .unwrap()
}
fn progress_for(root: &str, t: &UpdateTask, source: &str) -> UpdateProgress {
    if minute_ncnt(&t.period).is_some() {
        crate::collection_targets::test_admit(root, &[t.code.as_str()], &[]);
    }
    let mut p = UpdateProgress {
        campaign_id: "halt1-test".into(),
        target_date: "2026-09-04".into(),
        halt: Some(snapshot(source)),
        ..Default::default()
    };
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &[t.clone()]).unwrap();
    parallel_update::migrate(&mut p, &[t.clone()], 0);
    p
}
#[derive(Clone)]
struct HaltExecutor {
    status: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
    prepares: Arc<std::sync::atomic::AtomicUsize>,
    snap: halt::Snapshot,
    keys: usize,
    state: Option<Arc<EngineState>>,
    row_root: Option<String>,
    empty_ls_attempts: usize,
    /// Signals each completed health observation (explicit, no wall-clock window).
    observed: Option<tokio::sync::mpsc::UnboundedSender<()>>,
}
impl HaltExecutor {
    fn new(source: &str, status: &'static str) -> Self {
        Self {
            status,
            calls: Default::default(),
            prepares: Default::default(),
            snap: snapshot(source),
            keys: 1,
            state: None,
            row_root: None,
            empty_ls_attempts: 0,
            observed: None,
        }
    }
}
impl UpdateExecutor for HaltExecutor {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn collection_state(&self) -> Option<&EngineState> {
        self.state.as_deref()
    }
    fn fixture_keys(&self) -> usize {
        self.keys
    }
    fn target_row_stored(&self, root: &str, task: &UpdateTask, date: &str) -> bool {
        self.row_root.is_some() && stored_target_row(root, task, date)
    }
    fn prepare_halt<'a>(
        &'a mut self,
        date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
        self.prepares.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let snapshot = match &self.state {
                Some(state) => halt::prepare(state, date).await,
                None => self.snap.clone(),
            };
            if let Some(observed) = &self.observed {
                let _ = observed.send(());
            }
            Some(snapshot)
        })
    }
    fn halt_status<'a>(
        &'a mut self,
        symbol: &'a str,
        _: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<halt::Check>> + Send + 'a>> {
        self.calls.lock().unwrap().push(format!("status:{symbol}"));
        let s = self.status;
        Box::pin(async move {
            if s == "error" {
                anyhow::bail!("fixture unavailable")
            };
            Ok(halt::Check {
                status: s.into(),
                attempts: 1,
                proof_ids: vec!["status-proof".into()],
            })
        })
    }
    fn execute<'a>(
        &'a mut self,
        t: &'a UpdateTask,
        p: UpdateProvider,
        _: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{}:{}", p.as_str(), t.code));
        if self.empty_ls_attempts > 0 {
            self.empty_ls_attempts -= 1;
            return Box::pin(async {
                Err(fixture_error(
                    UpdateErrorKind::Deterministic,
                    "provider_empty",
                    "delayed target",
                ))
            });
        }
        if let Some(root) = &self.row_root {
            assert_eq!(p, UpdateProvider::Kis);
            // Daily rows encode the date at UTC midnight; minute rows encode
            // a real morning execution (09:30 KST), before an intraday halt.
            let minute = if t.period == "D" { 0 } else { 30 };
            let row = Candle::new(
                Utc.with_ymd_and_hms(2026, 9, 4, 0, minute, 0)
                    .unwrap()
                    .timestamp(),
                100.,
                101.,
                99.,
                100.,
                10.,
            );
            write_candles(root, &t.venue, &t.period, &t.code, &[row]).unwrap();
            return Box::pin(async {
                Ok(UpdateProviderSuccess::Complete {
                    rows: 1,
                    proof_ids: vec![],
                })
            });
        }
        Box::pin(async {
            Err(fixture_error(
                UpdateErrorKind::Deterministic,
                "provider_empty",
                "fixture today empty",
            ))
        })
    }
}

#[tokio::test]
async fn halt1_kis_status_after_ls_empty_zero_supplements_and_reserved_restart() {
    for period in ["D"] {
        let root_dir = temp_data_root("halt-kis");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let t = task(&format!("krx:006380:{period}"));
        let mut p = progress_for(&root, &t, "kis");
        let mut e = HaltExecutor::new("kis", "halted");
        run_one_update_task(
            &root,
            &mut p,
            &t,
            &mut e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        let s = &p.coordinates[&coordinate_id(&p, &t)];
        assert_eq!(s.coverage_state, UpdateCoverageState::NotExpected);
        assert_eq!(s.ls_attempts, 0);
        assert_eq!(s.kis_attempts, 1);
        assert_eq!(
            e.calls.lock().unwrap().as_slice(),
            ["kis:006380", "status:006380"]
        );
        assert_eq!(s.halt.attempts, 1);
        assert_eq!(
            e.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|v| v.starts_with("status:"))
                .count(),
            1
        );
        save_update_progress(&root, &p).unwrap();
        let mut loaded = parallel_update::load(&root).unwrap();
        let before = e.calls.lock().unwrap().len();
        parallel_update::run(
            &root,
            &mut loaded,
            &[t],
            &e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(e.calls.lock().unwrap().len(), before);
    }
    // A crash after a status reservation cannot repeat it or credit it as halt.
    let root_dir = temp_data_root("halt-reservation");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let t = task("krx:006380:D");
    let mut p = progress_for(&root, &t, "kis");
    let id = coordinate_id(&p, &t);
    p.coordinates.get_mut(&id).unwrap().halt = halt::Check {
        status: "unverified".into(),
        attempts: 1,
        ..Default::default()
    };
    p.coordinates.get_mut(&id).unwrap().kis_attempts = 2;
    p.coordinates.get_mut(&id).unwrap().execution_state = UpdateExecutionState::KisRetryWait;
    let mut e = HaltExecutor::new("kis", "halted");
    save_update_progress(&root, &p).unwrap();
    let mut p = parallel_update::load(&root).unwrap();
    run_one_update_task(
        &root,
        &mut p,
        &t,
        &mut e,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert!(e.calls.lock().unwrap().is_empty());
    assert!(!p.coordinates[&id].coverage_state.is_complete());
}

#[tokio::test]
async fn halt1_unknown_liquidation_and_nonhalt_stay_missing() {
    for (source, status, symbol, label) in [
        ("ls", "halted", "121850", "정지 아님·봉 없음"),
        (
            "kis",
            "liquidation",
            "008290",
            "정리매매·봉 없음(진단 전용)",
        ),
        ("kis", "error", "006380", "정지 미확인·봉 없음"),
    ] {
        let root_dir = temp_data_root("halt-negative");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let t = task(&format!("krx:{symbol}:D"));
        let mut p = progress_for(&root, &t, source);
        let mut e = HaltExecutor::new(source, status);
        run_one_update_task(
            &root,
            &mut p,
            &t,
            &mut e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert!(!p.coordinates[&coordinate_id(&p, &t)]
            .coverage_state
            .is_complete());
        recompute_update_totals(&mut p);
        assert_eq!(p.halt_summary[label], 1);
        if source == "ls" {
            assert_eq!(
                e.calls.lock().unwrap().as_slice(),
                ["kis:121850", "kis:121850"]
            );
        }
    }
    let root_dir = temp_data_root("halt-selected-failure");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let t = task("krx:006380:D");
    let mut p = progress_for(&root, &t, "ls");
    p.halt.as_mut().unwrap().complete = false;
    let mut e = HaltExecutor::new("ls", "halted");
    run_one_update_task(
        &root,
        &mut p,
        &t,
        &mut e,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!(
        p.coordinates[&coordinate_id(&p, &t)].halt.status,
        "unverified"
    );
    assert!(
        !e.calls
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.starts_with("status:")),
        "no source switch"
    );
}

#[tokio::test]
async fn halt1_previous_date_nxt_and_periods_are_not_exempted() {
    for key in ["nxt:006380:D", "krx:006380:W", "krx:006380:D"] {
        let root_dir = temp_data_root("halt-scope");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let t = task(key);
        let mut p = progress_for(&root, &t, "ls");
        if key == "krx:006380:D" {
            p.halt
                .as_mut()
                .unwrap()
                .entries
                .get_mut("006380")
                .unwrap()
                .start = "2026-09-05".into();
        }
        let mut e = HaltExecutor::new("ls", "halted");
        run_one_update_task(
            &root,
            &mut p,
            &t,
            &mut e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert!(!e.calls.lock().unwrap().is_empty());
        assert!(!p.coordinates[&coordinate_id(&p, &t)]
            .coverage_state
            .is_complete());
    }
}

#[tokio::test]
async fn halt1_campaign_resume_keeps_selection_and_denominator() {
    let root_dir = temp_data_root("halt-campaign");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["006380"]);
    let mut e = HaltExecutor::new("ls", "halted");
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut e,
    )
    .await
    .unwrap();
    assert!(p.coverage_complete);
    assert_eq!(p.total, 1);
    assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
    assert_eq!(e.prepares.load(Ordering::SeqCst), 1);
    let mut interrupted = p.clone();
    interrupted.running = true;
    save_update_progress(&root, &interrupted).unwrap();
    e.snap = snapshot("kis");
    let resumed = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut e,
    )
    .await
    .unwrap();
    assert_eq!(resumed.halt.as_ref().unwrap().source, "ls");
    assert_eq!(e.prepares.load(Ordering::SeqCst), 1);
    assert_eq!(resumed.frozen_work_ref, p.frozen_work_ref);
    assert_eq!(resumed.total, p.total);
}

#[tokio::test]
async fn halt1_t1405_paginated_transport_retains_raw_and_rejects_partial_list() {
    for broken in [false, true] {
        let root_dir = temp_data_root("halt-pages");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = requests.clone();
        let app=axum::Router::new()
            .route("/v2/capabilities",axum::routing::get(||async {axum::Json(serde_json::json!({"key_pool":"v1","trs":{"t1405":{"healthy_keys":1,"unique_keys":1}}}))}))
            .route("/v2/execute",axum::routing::post(move |axum::Json(request):axum::Json<Value>|{
                let seen=seen.clone();async move {
                    seen.lock().unwrap().push(request.clone());
                    let next=request["continuation"]==true;
                    axum::Json(serde_json::json!({"status":200,"result":"success","attempts":1,"outcome_unknown":false,
                        "headers":{"tr_cont":if next{"N"}else{"Y"},"tr_cont_key":if next{""}else{"page-two"}},
                        "payload":{"rsp_cd":"00000","t1405OutBlock":{"cts_shcode":if next{""}else{"006380"}},
                            "t1405OutBlock1":[{"shcode":if next{"012170"}else{"006380"},"date":if next && broken{"bad"}else{"20260101"},"edate":""}]}}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine(&root, Some(crate::ls_rest::LsAuth::test_fixture_at(&base)));
        let today = Utc::now()
            .with_timezone(&crate::util::kst_offset())
            .date_naive()
            .to_string();
        let s = halt::prepare(&state, &today).await;
        assert_eq!(s.source, "ls");
        assert_eq!(s.complete, !broken);
        assert_eq!(s.entries.len(), if broken { 0 } else { 2 });
        assert_eq!(s.proof_ids.len(), 2);
        for id in &s.proof_ids {
            let bytes = std::fs::read(
                store_dir(&root)
                    .join("halt-evidence")
                    .join(format!("{id}.json")),
            )
            .unwrap();
            assert_eq!(hex::encode(Sha256::digest(&bytes)), *id);
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                v["response_sha256"],
                hex::encode(Sha256::digest(
                    v["raw_response"].as_str().unwrap().as_bytes()
                ))
            );
            assert!(DateTime::parse_from_rfc3339(v["collected_at"].as_str().unwrap()).is_ok());
        }
        let r = requests.lock().unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(
            r[0]["body"]["t1405InBlock"],
            serde_json::json!({"gubun":"0","jongchk":"2","cts_shcode":" "})
        );
        assert_eq!(r[0]["max_physical_attempts"], 1);
        assert_eq!(r[1]["body"]["t1405InBlock"]["cts_shcode"], "006380");
        assert_eq!(r[1]["continuation_key"], "page-two");
        assert_eq!(r[1]["tr"], "t1405");
        server.abort();
    }
}

#[tokio::test]
async fn halt1_real_source_health_selection_and_kis_raw_status() {
    for (healthy, ready, want) in [
        (1, true, "ls"),
        (1, false, "ls"),
        (0, true, "kis"),
        (0, false, "none"),
    ] {
        let root_dir = temp_data_root("halt-health");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let status_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = status_calls.clone();
        let app=axum::Router::new()
            .route("/v2/capabilities",axum::routing::get(move ||async move{axum::Json(serde_json::json!({"key_pool":"v1","trs":{"t1405":{"healthy_keys":healthy,"unique_keys":1}}}))}))
            .route("/v2/execute",axum::routing::post(||async{axum::http::StatusCode::SERVICE_UNAVAILABLE}))
            .route("/internal/candle-ingestion/domestic-halt/ready",axum::routing::get(move ||async move{(if ready{axum::http::StatusCode::OK}else{axum::http::StatusCode::SERVICE_UNAVAILABLE}, axum::Json(serde_json::json!({"ready":ready})))}))
            .route("/internal/candle-ingestion/domestic-halt/006380",axum::routing::get(move ||{let count=count.clone();async move{
                count.fetch_add(1,Ordering::SeqCst);
                let raw=r#"{ "rt_cd":"0", "output":{"iscd_stat_cls_code":"58","temp_stop_yn":"N","sltr_yn":"N"}}"#;
                axum::Json(serde_json::json!({"raw_response":raw,"response_sha256":hex::encode(Sha256::digest(raw.as_bytes()))}))
            }}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(
            &root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&base)),
            &base,
        );
        let today = Utc::now()
            .with_timezone(&crate::util::kst_offset())
            .date_naive()
            .to_string();
        let s = halt::prepare(&state, &today).await;
        assert_eq!(s.source, want);
        assert_eq!(s.complete, want == "kis");
        assert_eq!(status_calls.load(Ordering::SeqCst), 0);
        if want == "kis" {
            let status = halt::query_kis(&state, "006380", &today).await.unwrap();
            assert_eq!(status.status, "halted");
            assert_eq!(status.proof_ids.len(), 1);
            assert!(halt::query_kis(&state, "006380", "2000-01-01")
                .await
                .is_err());
            assert_eq!(status_calls.load(Ordering::SeqCst), 1);
        }
        server.abort();
    }
}

#[test]
fn halt1_t1405_schema_never_interprets_missing_rows_as_clear() {
    for p in [
        serde_json::json!({"rsp_cd":"00000","t1405OutBlock":{"cts_shcode":""}}),
        serde_json::json!({"rsp_cd":"failure","t1405OutBlock":{"cts_shcode":""},"t1405OutBlock1":[]}),
        serde_json::json!({"rsp_cd":"00000","t1405OutBlock":{"cts_shcode":""},"t1405OutBlock1":[{"shcode":"006380","date":"20260230","edate":""}]}),
    ] {
        assert!(halt::ls_page(&p, &mut Default::default()).is_err());
    }
}

#[tokio::test]
async fn halt1_minute_always_collects_ls_and_kis_ineligible_keeps_retries() {
    for source in ["ls", "kis"] {
        let root_dir = temp_data_root("halt-minute");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let t = task("krx:006380:1m");
        let mut p = progress_for(&root, &t, source);
        let mut e = HaltExecutor::new(source, "halted");
        run_one_update_task(
            &root,
            &mut p,
            &t,
            &mut e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(
            p.coordinates[&coordinate_id(&p, &t)].coverage_state,
            if source == "ls" {
                UpdateCoverageState::NotExpected
            } else {
                UpdateCoverageState::MissingTerminal
            }
        );
        let expected = if source == "ls" {
            vec!["kis:006380"]
        } else {
            vec!["kis:006380", "kis:006380"]
        };
        assert_eq!(*e.calls.lock().unwrap(), expected);
    }
}

#[tokio::test]
async fn halt1_kis_supplement_target_gate_preserves_ordinary_basis_checks() {
    let row = Candle::new(
        Utc.with_ymd_and_hms(2026, 9, 3, 0, 0, 0)
            .unwrap()
            .timestamp(),
        100.,
        101.,
        99.,
        100.,
        10.,
    );
    assert!(!halt::missing_target(&[row.clone()], "2026-09-04"));
    halt::provider_scope(true, async {
        assert!(halt::missing_target(&[row.clone()], "2026-09-04"));
        assert!(!halt::missing_target(&[row], "2026-09-03"));
    })
    .await;
}

#[tokio::test]
async fn halt1_intraday_halt_collects_real_rows_for_both_sources_and_periods() {
    for source in ["ls", "kis"] {
        for period in ["D", "1m"] {
            let root_dir = temp_data_root("halt-intraday");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let t = task(&format!("krx:006380:{period}"));
            let mut p = progress_for(&root, &t, source);
            p.halt
                .as_mut()
                .unwrap()
                .entries
                .get_mut("006380")
                .unwrap()
                .start = p.target_date.clone();
            let mut e = HaltExecutor::new(source, "halted");
            e.row_root = Some(root.clone());
            assert!(!stored_target_row(&root, &t, &p.target_date));
            run_one_update_task(
                &root,
                &mut p,
                &t,
                &mut e,
                &fixture_timing(),
                std::time::Instant::now(),
            )
            .await
            .unwrap();
            let id = coordinate_id(&p, &t);
            assert_eq!(
                p.coordinates[&id].coverage_state,
                UpdateCoverageState::CompleteKis
            );
            assert!(stored_target_row(&root, &t, &p.target_date));
            assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
            // Even a later empty-provider result cannot overwrite a stored
            // target with not_expected and make manual recovery ineligible.
            assert!(!halt::check_empty(&root, &mut p, &t, &mut e).await.unwrap());
            assert_eq!(
                p.coordinates[&id].coverage_state,
                UpdateCoverageState::CompleteKis
            );
            save_update_progress(&root, &p).unwrap();
            let loaded = parallel_update::load(&root).unwrap();
            assert_eq!(
                loaded.coordinates[&id].coverage_state,
                UpdateCoverageState::CompleteKis
            );
        }
    }
}

#[tokio::test]
async fn halt1_halt_continues_next_day_settles_only_after_missing_primary() {
    for period in ["D", "1m"] {
        let root_dir = temp_data_root("halt-next-day");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let t = task(&format!("krx:006380:{period}"));
        let mut p = progress_for(&root, &t, "ls");
        p.halt
            .as_mut()
            .unwrap()
            .entries
            .get_mut("006380")
            .unwrap()
            .start = "2026-09-03".into();
        let mut e = HaltExecutor::new("ls", "halted");
        run_one_update_task(
            &root,
            &mut p,
            &t,
            &mut e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        let id = coordinate_id(&p, &t);
        assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
        assert_eq!(
            p.coordinates[&id].coverage_state,
            UpdateCoverageState::NotExpected
        );
        assert_eq!(p.coordinates[&id].ls_attempts, 0);
        assert_eq!(p.coordinates[&id].ls_attempts, 0);
        assert!(!stored_target_row(&root, &t, &p.target_date));
        save_update_progress(&root, &p).unwrap();
        assert_eq!(
            parallel_update::load(&root).unwrap().coordinates[&id].coverage_state,
            UpdateCoverageState::NotExpected
        );
    }
}

#[tokio::test]
async fn halt1_zero_ls_health_waits_for_price_keys_for_both_status_sources() {
    for source in ["ls", "kis"] {
        for period in ["D", "1m"] {
            let root_dir = temp_data_root("halt-health-wait");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let t = task(&format!("krx:006380:{period}"));
            let mut p = progress_for(&root, &t, source);
            p.total = 1;
            let mut e = HaltExecutor::new(source, "halted");
            e.keys = 0;
            let mut timing = fixture_timing();
            timing.window = Some(std::time::Duration::from_millis(30));
            parallel_update::run(
                &root,
                &mut p,
                &[t.clone()],
                &e,
                &timing,
                std::time::Instant::now(),
            )
            .await
            .unwrap();
            let id = coordinate_id(&p, &t);
            assert!(e.calls.lock().unwrap().is_empty());
            assert_eq!(
                p.coordinates[&id].execution_state,
                UpdateExecutionState::Queued
            );
            assert_eq!(p.coordinates[&id].ls_attempts, 0);
            assert_eq!(p.coordinates[&id].ls_attempts, 0);
            // Once capacity returns the first price request remains LS,
            // including the campaign whose status source is KIS.
            e.keys = 1;
            e.row_root = Some(root.clone());
            p.stopped_because.clear();
            parallel_update::run(
                &root,
                &mut p,
                &[t],
                &e,
                &fixture_timing(),
                std::time::Instant::now(),
            )
            .await
            .unwrap();
            assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
            assert_eq!(
                p.coordinates[&id].coverage_state,
                UpdateCoverageState::CompleteKis
            );
            assert_eq!(p.halt.as_ref().unwrap().source, source);
        }
    }
}

#[tokio::test]
async fn halt1_health_observation_failure_rechecks_after_checkpoint_and_wait() {
    for failure in ["restart", "timeout", "missing_tr", "invalid_body"] {
        let root_dir = temp_data_root("halt-health-reobserve");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        // The coordinator keeps failing until the test signals recovery. A
        // call-count switch made the pre-run admission assertion depend on the
        // client's real-time 1s health cache still holding the first failure.
        let recovered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ready_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let page_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let h = recovered.clone();
        let r = ready_calls.clone();
        let page = page_calls.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(move || {
                let h = h.clone();
                async move {
                    if !h.load(Ordering::SeqCst) {
                        match failure {
                            "timeout" => tokio::time::sleep(std::time::Duration::from_millis(2200)).await,
                            "missing_tr" => return (axum::http::StatusCode::OK, serde_json::json!({"key_pool":"v1", "trs":{}}).to_string()),
                            "invalid_body" => return (axum::http::StatusCode::OK, "invalid JSON".into()),
                            _ => return (axum::http::StatusCode::SERVICE_UNAVAILABLE, String::new()),
                        }
                    }
                    (axum::http::StatusCode::OK, serde_json::json!({"key_pool":"v1","trs":{
                        "t1405":{"healthy_keys":1,"unique_keys":1},
                        "t8451":{"healthy_keys":1,"unique_keys":1}
                    }}).to_string())
                }
            }))
            .route("/internal/candle-ingestion/domestic-halt/ready", axum::routing::get(move || {
                let r = r.clone(); async move {
                    r.fetch_add(1, Ordering::SeqCst);
                    axum::Json(serde_json::json!({"ready":true}))
                }
            }))
            .route("/v2/execute", axum::routing::post(move |axum::Json(req): axum::Json<Value>| {
                let page = page.clone(); async move {
                    assert_eq!(req["tr"], "t1405");
                    page.fetch_add(1, Ordering::SeqCst);
                    axum::Json(serde_json::json!({"status":200,"result":"success","attempts":1,"outcome_unknown":false,
                        "headers":{"tr_cont":"N","tr_cont_key":""},
                        "payload":{"rsp_cd":"00000","t1405OutBlock":{"cts_shcode":""},
                        "t1405OutBlock1":[{"shcode":"006380","date":"20260101","edate":""}]}}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(
            &root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&base)),
            &base,
        );
        let today = Utc::now()
            .with_timezone(&crate::util::kst_offset())
            .date_naive()
            .to_string();
        let t = task("krx:006380:D");
        let mut p = progress_for(&root, &t, "ls");
        p.target_date = today.clone();
        p.total = 1;
        p.coordinates.clear();
        parallel_update::migrate(&mut p, &[t.clone()], 0);
        let mut e = HaltExecutor::new("ls", "halted");
        e.state = Some(state.clone());
        halt::refresh_selection(&root, &mut p, &mut e)
            .await
            .unwrap();
        assert_eq!(p.halt.as_ref().unwrap().source, "none");
        assert!(halt::selection_pending(&p));
        assert_eq!(
            ready_calls.load(Ordering::SeqCst),
            0,
            "failed observation must not select KIS"
        );
        assert_eq!(
            state
                .ls_auth
                .as_ref()
                .unwrap()
                .healthy_collection_keys("t8451")
                .await,
            0
        );
        // Recovery is visible only to an observation made after the signal:
        // the cached failure predates the dispatcher's one-second wait below.
        recovered.store(true, Ordering::SeqCst);
        // Round trip the actual checkpoint, then let the production dispatcher
        // re-observe after its existing one-second health wait.
        let mut loaded = parallel_update::load(&root).unwrap();
        assert!(halt::selection_pending(&loaded));
        parallel_update::run(
            &root,
            &mut loaded,
            &[t.clone()],
            &e,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(loaded.halt.as_ref().unwrap().source, "ls");
        assert!(loaded.halt.as_ref().unwrap().complete);
        assert_eq!(ready_calls.load(Ordering::SeqCst), 0);
        assert_eq!(page_calls.load(Ordering::SeqCst), 1);
        assert_eq!(e.prepares.load(Ordering::SeqCst), 2);
        assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
        assert_eq!(
            loaded.coordinates[&coordinate_id(&loaded, &t)].coverage_state,
            UpdateCoverageState::NotExpected
        );
        assert_eq!(
            parallel_update::load(&root).unwrap().halt.unwrap().source,
            "ls"
        );
        server.abort();
    }
}

#[tokio::test]
async fn halt1_campaign_resume_reselects_only_unobserved_health() {
    let root_dir = temp_data_root("halt-resume-unknown");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["006380"]);
    let mut e = HaltExecutor::new("ls", "halted");
    let mut timing = fixture_timing();
    timing.window = Some(std::time::Duration::from_millis(30));
    e.keys = 0;
    e.snap.source = "none".into();
    e.snap.complete = false;
    e.snap.reason = "ls_health_unverified".into();
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        timing,
        &mut e,
    )
    .await
    .unwrap();
    assert!(halt::selection_pending(&p));
    assert!(e.calls.lock().unwrap().is_empty());
    e.keys = 1;
    e.snap = snapshot("ls");
    let resumed = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut e,
    )
    .await
    .unwrap();
    assert_eq!(resumed.halt.as_ref().unwrap().source, "ls");
    assert_eq!(resumed.frozen_work_ref, p.frozen_work_ref);
    assert_eq!(resumed.total, p.total);
    assert_eq!(e.prepares.load(Ordering::SeqCst), 2);
    assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
}

// Observe actual atomic checkpoint replacements, including identical-byte writes.
#[cfg(target_os = "linux")]
struct CheckpointWrites(std::fs::File);
#[cfg(target_os = "linux")]
impl CheckpointWrites {
    fn watch(root: &str) -> Self {
        use std::os::fd::FromRawFd;
        let dir = std::ffi::CString::new(store_dir(root).to_str().unwrap()).unwrap();
        // SAFETY: valid NUL-terminated path; the owned File closes the descriptor.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        assert!(fd >= 0);
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        assert!(
            unsafe {
                libc::inotify_add_watch(fd, dir.as_ptr(), libc::IN_MOVED_TO | libc::IN_CREATE)
            } >= 0
        );
        Self(file)
    }
    fn drain(&mut self, root: &str) -> usize {
        use std::io::Read;
        let path = update_progress_path(root);
        let name = path.file_name().unwrap().as_encoded_bytes();
        let mut count = 0;
        let mut bytes = [0u8; 8192];
        loop {
            let n = match self.0.read(&mut bytes) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => panic!("inotify: {e}"),
            };
            assert!(n > 0);
            let mut pos = 0;
            while pos < n {
                // SAFETY: read_unaligned accepts the byte buffer alignment;
                // inotify returns whole records with the kernel-defined header.
                let event = unsafe {
                    std::ptr::read_unaligned(bytes[pos..].as_ptr().cast::<libc::inotify_event>())
                };
                assert_eq!(event.mask & libc::IN_Q_OVERFLOW, 0);
                let start = pos + std::mem::size_of::<libc::inotify_event>();
                let end = start + event.len as usize;
                let event_name = bytes[start..end].split(|b| *b == 0).next().unwrap();
                if event.mask & libc::IN_MOVED_TO != 0 && event_name == name {
                    count += 1;
                }
                pos = end;
            }
        }
        count
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn halt1_persistent_unverified_wait_writes_zero_then_recovery_once() {
    let root_dir = temp_data_root("halt-persistent-unverified");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let t = task("krx:006380:D");
    let mut p = progress_for(&root, &t, "ls");
    let mut e = HaltExecutor::new("ls", "halted");
    e.keys = 0;
    e.snap = halt::Snapshot {
        source: "none".into(),
        reason: "ls_health_unverified".into(),
        date: p.target_date.clone(),
        ..Default::default()
    };
    p.halt = Some(e.snap.clone());
    save_update_progress(&root, &p).unwrap();
    let mut writes = CheckpointWrites::watch(&root);
    // Wait for two completed unverified re-observations by explicit signal,
    // then cancel the dispatcher. A finite wall-clock window could close
    // before the second one-second refresh under load.
    let (observed, mut observations) = tokio::sync::mpsc::unbounded_channel();
    e.observed = Some(observed);
    {
        let tasks = [t.clone()];
        let timing = fixture_timing();
        let run = parallel_update::run(
            &root,
            &mut p,
            &tasks,
            &e,
            &timing,
            std::time::Instant::now(),
        );
        tokio::pin!(run);
        for _ in 0..2 {
            tokio::select! {
                // Take a queued signal before polling the dispatcher again, so
                // no third refresh can slip in after the second one.
                biased;
                signal = observations.recv() => signal.unwrap(),
                result = &mut run => panic!("dispatcher ended while health was unverified: {result:?}"),
            }
        }
    }
    e.observed = None;
    assert_eq!(e.prepares.load(Ordering::SeqCst), 2);
    assert_eq!(
        writes.drain(&root),
        0,
        "unchanged unknown health must not rewrite checkpoints"
    );
    assert!(e.calls.lock().unwrap().is_empty());
    p = parallel_update::load(&root).unwrap();
    assert!(halt::selection_pending(&p));
    e.snap = snapshot("ls");
    halt::refresh_selection(&root, &mut p, &mut e)
        .await
        .unwrap();
    assert_eq!(
        writes.drain(&root),
        1,
        "recovered selection is published once"
    );
    assert_eq!(
        parallel_update::load(&root).unwrap().halt.unwrap().source,
        "ls"
    );
    e.keys = 1;
    parallel_update::run(
        &root,
        &mut p,
        &[t.clone()],
        &e,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!(e.calls.lock().unwrap().as_slice(), ["kis:006380"]);
    assert_eq!(
        p.coordinates[&coordinate_id(&p, &t)].coverage_state,
        UpdateCoverageState::NotExpected
    );
}

#[tokio::test]
async fn halt1_designation_day_retries_ls_before_settlement_or_real_row() {
    for period in ["D", "1m"] {
        for recovered in [false, true] {
            let root_dir = temp_data_root("halt-designation-retry");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let t = task(&format!("krx:006380:{period}"));
            let mut p = progress_for(&root, &t, "ls");
            p.halt
                .as_mut()
                .unwrap()
                .entries
                .get_mut("006380")
                .unwrap()
                .start = p.target_date.clone();
            let mut e = HaltExecutor::new("ls", "halted");
            if recovered {
                e.empty_ls_attempts = 1;
                e.row_root = Some(root.clone());
            }
            run_one_update_task(
                &root,
                &mut p,
                &t,
                &mut e,
                &fixture_timing(),
                std::time::Instant::now(),
            )
            .await
            .unwrap();
            let id = coordinate_id(&p, &t);
            assert_eq!(
                e.calls.lock().unwrap().as_slice(),
                ["kis:006380", "kis:006380"]
            );
            assert_eq!(
                p.coordinates[&id].kis_attempts,
                kis_attempt_limit(UpdateErrorKind::Deterministic)
            );
            assert_eq!(p.coordinates[&id].ls_attempts, 0);
            let expected = if recovered {
                UpdateCoverageState::CompleteKis
            } else {
                UpdateCoverageState::NotExpected
            };
            assert_eq!(p.coordinates[&id].coverage_state, expected);
            assert_eq!(stored_target_row(&root, &t, &p.target_date), recovered);
            save_update_progress(&root, &p).unwrap();
            assert_eq!(
                parallel_update::load(&root).unwrap().coordinates[&id].coverage_state,
                expected
            );
        }
    }
}
