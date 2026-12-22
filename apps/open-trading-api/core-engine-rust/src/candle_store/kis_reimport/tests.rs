use super::*;
use crate::candle_ingestion_fetch::{index_bucket_start, index_next_bucket};
use crate::candle::Candle;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

struct Fixture {
    root: std::path::PathBuf,
    canonical: std::path::PathBuf,
    staging: std::path::PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = crate::test_temp::unique_path("p5f1");
        let canonical = root.join("canonical");
        let staging = root.join("staging");
        std::fs::create_dir_all(&canonical).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        for path in [
            "candle-store/_update.json",
            "candle-store/_progress.json",
            "series-date-ledger/sentinel.json",
        ] {
            let path = canonical.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "{\"untouched\":true}").unwrap();
        }
        // C3: U10 재적재는 수집 대상 equity 좌표만 받는다 — 시험 좌표를 대상으로 둔다.
        let codes: Vec<String> = ["005930", "000660", "0000D0"]
            .into_iter()
            .map(String::from)
            .chain((0..12).map(|i| format!("{i:06}")))
            .collect();
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        crate::collection_targets::test_admit(&canonical, &codes, &[]);
        Self {
            root,
            canonical,
            staging,
        }
    }
    fn original(&self, coordinate: &Coordinate, rows: &[Row]) {
        let path = self.canonical.join(coordinate.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Actual legacy six-column input: do not retroactively label it LS.
        let bytes = rows
            .iter()
            .map(|r| {
                let c = r.candle;
                format!(
                    "{},{},{},{},{},{}\n",
                    c.ts, c.open, c.high, c.low, c.close, c.volume
                )
            })
            .collect::<String>();
        std::fs::write(path, bytes).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn row(date: &str) -> Row {
    let ts = NaiveDate::parse_from_str(date, "%Y%m%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    Row::legacy(Candle::new(ts, 100.0, 110.0, 90.0, 105.0, 10.0))
}
fn spec(period: &str, start: &str, target: &str) -> RunSpec {
    RunSpec {
        run_id: "fixed-run".into(),
        code_version: "4fef12b0+SPLIT-P5F1".into(),
        row_exception_approval: None,
        badrow_policy: None,
        coordinates: vec![Coordinate {
            venue: "krx".into(),
            period: period.into(),
            code: "005930".into(),
            start: start.into(),
            target: target.into(),
            path: None,
        }],
    }
}
fn snapshot(root: &Path) -> BTreeMap<String, String> {
    fn visit(root: &Path, path: &Path, hashes: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, hashes);
            } else {
                hashes.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    sha(&std::fs::read(path).unwrap()),
                );
            }
        }
    }
    let mut hashes = BTreeMap::new();
    visit(root, root, &mut hashes);
    hashes
}

async fn mock(
    fixture: &Fixture,
    rows: Vec<Row>,
    fail_call: usize,
) -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let manifest_path = fixture.staging.join("fixed-run/manifest.json");
    let app = axum::Router::new().route("/internal/candle-ingestion/:family/:code", axum::routing::get(move |axum::extract::Path((family, code)): axum::extract::Path<(String, String)>, axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
        let (rows, observed, manifest_path) = (rows.clone(), observed.clone(), manifest_path.clone());
        async move {
            let count = observed.fetch_add(1, Ordering::SeqCst) + 1;
            let durable: Manifest = serde_json::from_slice(&std::fs::read(manifest_path).unwrap()).unwrap();
            assert_eq!(durable.calls, count as u64, "reservation must precede delivery");
            assert_eq!(durable.candidates[0].calls, count as u32);
            // Match the real gateway: unified period requests need admission.
            if q["venue"] == "UN" && matches!(q["period"].as_str(), "W" | "M" | "Y") {
                return (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({"error":"execution_window_required"})));
            }
            if matches!(q["period"].as_str(), "W" | "M" | "Y") {
                let from = NaiveDate::parse_from_str(&q["from"], "%Y%m%d").unwrap();
                let to = NaiveDate::parse_from_str(&q["to"], "%Y%m%d").unwrap();
                assert_eq!(from, index_bucket_start(&q["period"], from), "partial first bucket");
                assert_eq!(to.succ_opt().unwrap(), index_next_bucket(&q["period"], index_bucket_start(&q["period"], to)), "partial last bucket");
            }
            if count == fail_call {
                return (axum::http::StatusCode::BAD_GATEWAY, axum::Json(json!({"error":"synthetic-private-text", "page_failure":{"http_status":500,"classification":"http","msg_cd":"EGW00201","body_sha256":"a".repeat(64)}, "authorization":"synthetic-private-header","account":"synthetic-private-account"})));
            }
            let raw_rows: Vec<_> = rows.iter().rev().filter_map(|r| {
                let date = chrono::DateTime::from_timestamp(r.candle.ts, 0).unwrap().format("%Y%m%d").to_string();
                if date < q["from"] || date > q["to"] { return None; }
                // A row whose candle breaks OHLC order is sent as such so integrity can be exercised.
                let bad = r.candle.high < r.candle.low;
                let (hgpr, lwpr) = if bad { ("90", "110") } else { ("110", "90") };
                let (hgpr,lwpr) = if r.candle.open == 0.0 { ("0","0") } else { (hgpr,lwpr) };
                let op = r.candle.open.to_string();
                let cl = r.candle.close.to_string();
                let vol = r.candle.volume.to_string();
                Some(json!({"stck_bsop_date":date,"stck_oprc":op,"stck_hgpr":hgpr,"stck_lwpr":lwpr,"stck_clpr":cl,"acml_vol":vol,"bstp_nmix_oprc":"100","bstp_nmix_hgpr":hgpr,"bstp_nmix_lwpr":lwpr,"bstp_nmix_prpr":"105"}))
            }).take(100).collect();
            let raw = json!({"rt_cd":"0","output2":raw_rows,"fixture_page_call":count}).to_string();
            let index = family == "domestic-index";
            let mut query = json!({"FID_COND_MRKT_DIV_CODE":q["venue"],"FID_INPUT_ISCD":code,"FID_INPUT_DATE_1":q["from"],"FID_INPUT_DATE_2":q["to"],"FID_PERIOD_DIV_CODE":q["period"],"FID_ORG_ADJ_PRC":"0"});
            if index { query["FID_COND_MRKT_DIV_CODE"] = json!("U"); query.as_object_mut().unwrap().remove("FID_ORG_ADJ_PRC"); }
            (axum::http::StatusCode::OK, axum::Json(json!({
                "raw_response":raw,"response_sha256":sha(raw.as_bytes()),
                "request":{"method":"GET","path":if index {"/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice"} else {"/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice"},"tr_id":if index {"FHKUP03500100"} else {"FHKST03010100"},
                    "headers":{"ignored":"not retained"},
                    "query":query}
            })))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}"), calls, server)
}

fn long_history() -> Vec<Row> {
    let start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    (0..201)
        .map(|n| {
            row(&(start + chrono::Duration::days(n))
                .format("%Y%m%d")
                .to_string())
        })
        .collect()
}

fn exception_spec(rows: &[Row]) -> RunSpec {
    let mut spec = spec("D", "20260101", "20260720");
    let mut entries: Vec<_> = rows.iter().filter_map(|r| {
        let bad = crate::candle_integrity::violations(&[r.candle]);
        let v = bad.first()?;
        let date = chrono::DateTime::from_timestamp(r.candle.ts,0).unwrap().format("%Y%m%d").to_string();
        let zero = r.candle.open == 0.0;
        let raw = json!({"stck_bsop_date":date,"stck_oprc":r.candle.open.to_string(),
            "stck_hgpr":if zero {"0"} else {"90"},"stck_lwpr":if zero {"0"} else {"110"},
            "stck_clpr":r.candle.close.to_string(),"acml_vol":r.candle.volume.to_string(),
            "bstp_nmix_oprc":"100","bstp_nmix_hgpr":if zero {"0"} else {"90"},
            "bstp_nmix_lwpr":if zero {"0"} else {"110"},"bstp_nmix_prpr":"105"});
        let strings: BTreeMap<String,String> = serde_json::from_value(raw.clone()).unwrap();
        Some(json!({"provider":"kis","tr_id":"FHKST03010100","venue":"krx","market":"J","period":"D",
            "code":"005930","fid_org_adj_prc":"0","date":date,"violation_kind":serde_json::to_value(v.kind).unwrap(),
            "raw_row":raw,"raw_row_sha256":sha(&serde_json::to_vec(&strings).unwrap()),
            "reason_note":"synthetic provider error","approval_ref":"synthetic reviewed approval",
            "source_evidence":{"run_id":"source","coordinate_index":0,"page_index":0,
                "raw_response_ref":format!("candle-ingestion/provider-raw/{}.json","a".repeat(64)),
                "response_sha256":"a".repeat(64),"provider_document_id":"b".repeat(64)}}))
    }).collect();
    // Unused approvals outside this coordinate/request do not make it stale.
    let mut other=entries[0].clone();other["code"]=json!("000660");entries.push(other);
    let mut outside=entries[0].clone();outside["date"]=json!("20250101");outside["raw_row"]["stck_bsop_date"]=json!("20250101");
    let strings: BTreeMap<String,String>=serde_json::from_value(outside["raw_row"].clone()).unwrap();
    outside["raw_row_sha256"]=json!(sha(&serde_json::to_vec(&strings).unwrap()));entries.push(outside);
    let bytes = json!({"schema_version":1,"row_hash_version":"kis-raw-row-strings-v1","entries":entries}).to_string();
    spec.row_exception_approval = Some(row_exceptions::ApprovalSnapshot {
        approval_file_sha256:sha(bytes.as_bytes()),approval_file_json:bytes,
    });
    spec
}

#[tokio::test]
async fn provider_row_exceptions_collect_resume_apply_and_report() {
    let f = Fixture::new();
    let _owner = crate::series_ledger_store::test_owner(&f.canonical);
    let mut rows = long_history();
    for i in [14,104] { rows[i].candle.high=90.0; rows[i].candle.low=110.0; }
    rows[110].candle = Candle::new(rows[110].candle.ts,0.0,0.0,0.0,0.0,0.0);
    let spec = exception_spec(&rows);
    let old: Vec<_> = rows.iter().filter(|r| crate::candle_integrity::violations(&[r.candle]).is_empty()).cloned().collect();
    f.original(&spec.coordinates[0], &old);
    let (url, _, server) = mock(&f,rows.clone(),2).await;
    let first = collect(&f.staging,&f.canonical,&url,&spec).await.unwrap();
    assert_eq!(first.candidates[0].termination,"page_fetch_failed");
    assert!(first.candidates[0].row_exceptions_applied.is_empty(), "first normal page must not consume future approvals");
    assert!(first.candidates[0].failure_detail.is_none(), "unreached approvals are not stale");
    let m = collect(&f.staging,&f.canonical,&url,&spec).await.unwrap();
    let c = &m.candidates[0];
    assert!(c.comparison.eligible,"{:?} {:?}",c.comparison.reasons,c.failure_detail);
    assert_eq!(c.row_exceptions_applied.len(),3);
    assert_eq!(c.comparison.candidate.rows_by_source["kis"],198);
    assert!(c.failure_detail.is_none());
    let run = f.staging.join(&spec.run_id);
    let detail = operator::coordinate_status(&f.staging,&spec.run_id,0,None).unwrap();
    let summary = operator::coordinate_summaries(&f.staging,&spec.run_id).unwrap();
    assert_eq!(detail["row_exceptions_applied"],summary["coordinates"][0]["row_exceptions_applied"]);
    assert_eq!(detail["approval_file_sha256"],json!(spec.row_exception_approval.as_ref().unwrap().approval_file_sha256));
    // Exact same row on a changed page remains one logical exclusion, with both
    // current page occurrences; distinct raw at the date is never deduped away.
    let p=&c.pages[1];
    let raw=read_fixed(&run,&p.provider.raw_response_ref,&p.page.response_hash).unwrap();
    let payload: Value=serde_json::from_slice(&raw).unwrap();
    let candles=kis_pages::parse_task_rows(&c.coordinate.task(),&payload,&p.page.cursor_before).unwrap();
    let mut replay=row_exceptions::Replay::new(row_exceptions::pinned(&spec).unwrap(),&c.coordinate);
    replay.filter(&raw,candles.clone(),p,0).unwrap();
    let mut other=payload.clone(); other["msg1"]=json!("different surrounding page");
    let bytes=serde_json::to_vec(&other).unwrap();
    let mut p2=p.clone();p2.page.response_hash=sha(&bytes);
    replay.filter(&bytes,candles.clone(),&p2,1).unwrap();
    let observed=replay.finish(false).unwrap();
    assert_eq!(observed.len(),2);assert!(observed.iter().all(|r| r.page_evidence.len()==2));
    let mut ambiguous=payload.clone();
    let mut duplicate=ambiguous["output2"][0].clone();duplicate["extra"]=json!("different");
    ambiguous["output2"].as_array_mut().unwrap().push(duplicate);
    let mut replay=row_exceptions::Replay::new(row_exceptions::pinned(&spec).unwrap(),&c.coordinate);
    assert!(replay.filter(&serde_json::to_vec(&ambiguous).unwrap(),candles,p,0).is_err());
    let mut without=spec.clone();without.row_exception_approval=None;
    assert!(candidate_rows(&run,&f.canonical,c,&without).is_err());
    // Recomputed snapshot hashes cannot authorize changed raw rows or stale dates.
    for stale in [false,true] {
        let mut changed=spec.clone();
        let snapshot=changed.row_exception_approval.as_mut().unwrap();
        let mut file: Value=serde_json::from_str(&snapshot.approval_file_json).unwrap();
        let original_entry=file["entries"][0].clone();
        let entry=&mut file["entries"][0];
        if stale {entry["date"]=json!("20260202");entry["raw_row"]["stck_bsop_date"]=json!("20260202");}
        else {entry["raw_row"]["extra"]=json!("changed");}
        let strings: BTreeMap<String,String>=serde_json::from_value(entry["raw_row"].clone()).unwrap();
        entry["raw_row_sha256"]=json!(sha(&serde_json::to_vec(&strings).unwrap()));
        if stale {file["entries"].as_array_mut().unwrap().push(original_entry);}
        snapshot.approval_file_json=file.to_string();snapshot.approval_file_sha256=sha(snapshot.approval_file_json.as_bytes());
        let error=candidate_rows(&run,&f.canonical,c,&changed).unwrap_err();
        if stale {assert_eq!(error.to_string(),"row exception completion failed");}
    }
    let receipt = apply_coordinate(&f.staging,&f.canonical,&spec,0).await.unwrap();
    assert_eq!(receipt.projection,"applied");
    assert_eq!(receipt.manifest_sha256,sha(&std::fs::read(run.join("manifest.json")).unwrap()));
    // The pinned synthetic file differs from the currently embedded real list.
    assert_ne!(row_exceptions::embedded().unwrap().0,spec.row_exception_approval.as_ref().unwrap().approval_file_sha256);
    let replay = candidate_rows(&run,&f.canonical,c,&spec).unwrap();
    assert_eq!(replay.1,c.row_exceptions_applied);
    // A fresh complete collection changes surrounding page bytes/call indices,
    // while the exact approved row survives collect, proof validation and apply.
    let f2=Fixture::new();
    let _owner2=crate::series_ledger_store::test_owner(&f2.canonical);
    f2.original(&spec.coordinates[0],&old);
    let (url2,_,server2)=mock(&f2,rows,0).await;
    let m2=collect(&f2.staging,&f2.canonical,&url2,&spec).await.unwrap();
    assert!(m2.candidates[0].comparison.eligible);
    let again=&m2.candidates[0].row_exceptions_applied;
    assert_eq!(again[0].raw_row_sha256,c.row_exceptions_applied[0].raw_row_sha256);
    assert_ne!(again[0].page_evidence,c.row_exceptions_applied[0].page_evidence);
    assert_eq!(apply_coordinate(&f2.staging,&f2.canonical,&spec,0).await.unwrap().projection,"applied");
    server2.abort();server.abort();
}

#[test]
fn unit2_provider_row_exceptions_schema_old_spec_and_operational_status() {
    let old = br#"{"run_id":"fixed-run","code_version":"old","coordinates":[]}"#;
    let spec: RunSpec = serde_json::from_slice(old).unwrap();
    assert_eq!(serde_json::to_vec(&spec).unwrap(),old);
    assert_eq!(sha(&serde_json::to_vec(&spec).unwrap()),sha(old));
    let f=Fixture::new();
    crate::provider_bad_rows::tests::initialize(f.canonical.to_str().unwrap());
    let status=operator::status_envelope(f.canonical.to_str().unwrap()).unwrap();
    assert_eq!(status["runs"],json!([]));
    assert_eq!(status["current_approval_entry_count"],18);
    let (hash,file)=row_exceptions::embedded().unwrap();
    assert_eq!(file.entries.len(),18);
    assert_eq!(status["current_approval_source"],"operational");
    let policy=crate::provider_bad_rows::policy::current(f.canonical.to_str().unwrap()).unwrap();
    assert_eq!(status["current_approval_file_sha256"],policy.approval_snapshot_sha256);
    assert_ne!(status["current_approval_file_sha256"],hash);
    // The generated PRE-1B row hash must also be Rust's full-object canonical hash.
    let entry=&file.entries[0];
    let encoded=serde_json::to_value(entry).unwrap();
    assert_eq!(encoded["raw_row_sha256"],"625b626071b29949642d37f9afdcf76b49a87ce37a484f7a4e4692596a12f182");
    let row: BTreeMap<String,String>=serde_json::from_value(encoded["raw_row"].clone()).unwrap();
    assert_eq!(sha(&serde_json::to_vec(&row).unwrap()),encoded["raw_row_sha256"].as_str().unwrap());
    let mut changed=spec.clone();
    changed.row_exception_approval=row_exceptions::current_snapshot().unwrap();
    changed.row_exception_approval.as_mut().unwrap().approval_file_json.push(' ');
    assert!(row_exceptions::pinned(&changed).is_err());
    let original=row_exceptions::current_snapshot().unwrap().unwrap().approval_file_json;
    let mut numeric: Value=serde_json::from_str(&original).unwrap();
    numeric["entries"][0]["raw_row"]["stck_oprc"]=json!(1364);
    let mut unsupported: Value=serde_json::from_str(&original).unwrap();
    unsupported["entries"][0]["violation_kind"]=json!("negative_volume");
    let compact=serde_json::from_str::<Value>(&original).unwrap().to_string();
    let duplicate=compact.replacen("\"stck_oprc\":\"1364\"", "\"stck_oprc\":\"1364\",\"stck_oprc\":\"1364\"",1);
    assert_ne!(duplicate,compact);
    for raw in [numeric.to_string(),unsupported.to_string(),duplicate] {
        let mut invalid=spec.clone();
        invalid.row_exception_approval=Some(row_exceptions::ApprovalSnapshot {
            approval_file_sha256:sha(raw.as_bytes()),approval_file_json:raw,
        });
        assert!(row_exceptions::pinned(&invalid).is_err());
    }
}

#[tokio::test]
async fn unit2_operational_collect_seals_target_gap_and_apply_checks_current_pin() {
    let f=Fixture::new();let _owner=crate::series_ledger_store::test_owner(&f.canonical);
    crate::provider_bad_rows::tests::initialize(f.canonical.to_str().unwrap());
    let mut spec=spec("D","20030102","20030104");
    spec.badrow_policy=Some(crate::provider_bad_rows::policy::current(f.canonical.to_str().unwrap()).unwrap());
    let mut rows=vec![row("20030102"),row("20030103"),row("20030104")];
    f.original(&spec.coordinates[0],&rows[..2]);rows[2].candle.high=90.;rows[2].candle.low=110.;
    let before=std::fs::read(f.canonical.join(spec.coordinates[0].path())).unwrap();
    let (url,calls,server)=mock(&f,rows,0).await;
    let m=collect(&f.staging,&f.canonical,&url,&spec).await.unwrap();let c=&m.candidates[0];
    assert!(c.comparison.eligible,"{:?} {:?}",c.comparison.reasons,c.failure_detail);
    assert_eq!(c.provider_bad_rows.len(),1);assert_eq!(c.comparison.candidate.rows_by_source["kis"],2);
    assert_eq!(calls.load(Ordering::SeqCst),1);assert!(c.row_exceptions_applied.is_empty());
    let root=f.canonical.to_str().unwrap();let doc=crate::provider_bad_rows::load(root).unwrap();let item=&doc.items[&c.provider_bad_rows[0]];
    crate::provider_bad_rows::mutate(root,"approve",&crate::provider_bad_rows::Mutation{items:vec![crate::provider_bad_rows::Selection{id:item.id.clone(),revision:item.revision,raw_row_sha256:item.observation.raw_row_sha256.clone()}],reason:"synthetic operator exclusion".into(),ledger_request_id:"op-new-pin".into()},chrono::Utc::now()).unwrap();
    let receipt=apply_coordinate(&f.staging,&f.canonical,&spec,0).await.unwrap();
    assert_eq!(receipt.projection,"recheck_required");assert!(receipt.error.as_deref().unwrap().contains("approval_changed"));
    assert_eq!(std::fs::read(f.canonical.join(spec.coordinates[0].path())).unwrap(),before);
    assert!(!f.staging.join("fixed-run/applications/0").exists());server.abort();
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn inspect_blocked_on_manifest_does_not_block_collector_status() {
    use crate::candle_store::collection_gate;
    use axum::extract::{Path as HttpPath, State};
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::time::Duration;

    let f = Fixture::new();
    let parent = f.canonical.with_file_name("canonical-kis-reimport");
    let spec = spec("D", "20260101", "20260102");
    let run = parent.join(&spec.run_id);
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(parent.join("fixed-run.intent.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    let fifo = run.join("manifest.json");
    let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // Exercise collect's actual synchronous read without a production test hook.
    assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new().write(true).open(fifo).unwrap();
        let _ = entered_tx.send(());
        // A real thread releases even if the async executor regresses and stalls.
        let released_by_status = release_rx.recv_timeout(Duration::from_secs(5)).is_ok();
        file.write_all(b"{}").unwrap();
        released_by_status
    });
    let state = Arc::new(crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        ls_auth: None,
        candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(f.canonical.to_str().unwrap()).unwrap()),
        data_root: f.canonical.to_str().unwrap().into(),
        gateway_internal_url: "http://127.0.0.1:9".into(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    let intent = json!({"run_id":spec.run_id,"artifact_sha256":"","coordinates":[]}).to_string();
    let request = serde_json::from_value(json!({
        "scope_ref":format!("reimport1:{}", sha(intent.as_bytes())),
        "intent_json":intent,"operation_digest":"a".repeat(64)
    })).unwrap();
    let accepted = operator::post_handler(State(state.clone()), HttpPath("inspect".into()), axum::Json(request)).await.unwrap();
    assert_eq!(accepted.0["inspection"], "accepted");
    entered_rx.await.unwrap();
    let status = tokio::time::timeout(Duration::from_secs(2), collection_gate::get_handler(State(state))).await;
    let busy = crate::backfill_util::file_lock(&run.join("operator-lock")).try_lock().is_err();
    let _ = release_tx.send(());
    let released_by_status = writer.join().unwrap();
    // Wait for the detached inspection's report and guard release before cleanup.
    let lock = crate::backfill_util::file_lock(&run.join("operator-lock"));
    let _guard = tokio::time::timeout(Duration::from_secs(2), lock.lock()).await.unwrap();
    assert!(released_by_status, "status must finish before the blocking read is released");
    assert!(busy, "inspection must still own the operator lock during status");
    let status = status.expect("status must respond while inspect is blocked").0;
    assert_eq!(status["maintenance"], true);
    assert_eq!(status["writers"], 0);
    assert_eq!(status["inflight"], 0);
    let outcome: Value = serde_json::from_slice(&std::fs::read(run.join("inspection-result.json")).unwrap()).unwrap();
    assert_eq!(outcome["inspection"], "failed", "synthetic invalid manifest must finish normally");
    assert!(collection_gate::maintenance(f.canonical.to_str().unwrap()).is_ok());
}

#[tokio::test]
async fn p5f1_multiple_pages_preserve_all_canonical_bytes() {
    let f = Fixture::new();
    let mut spec = spec("D", "20260101", "20260720");
    let mut unsupported = spec.coordinates[0].clone();
    unsupported.code = "ABC12_".into();
    spec.coordinates.push(unsupported);
    let rows = long_history();
    f.original(&spec.coordinates[0], &rows);
    let before = snapshot(&f.canonical);
    let (url, calls, server) = mock(&f, rows, 0).await;
    let m = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    let c = &m.candidates[0];
    assert!(c.comparison.eligible, "{:?}", c.comparison.reasons);
    assert_eq!(
        c.comparison.original.rows_by_source["legacy_unattributed"],
        201
    );
    assert_eq!(c.comparison.candidate.rows_by_source["kis"], 201);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(c.termination, "range_complete");
    assert_eq!(m.candidates[1].termination, "unsupported_coordinate");
    assert_eq!(m.candidates[1].calls, 0);
    assert_eq!(snapshot(&f.canonical), before);
    let run = f.staging.join(&spec.run_id);
    let candidate = parse_csv(
        &read_fixed(
            &run,
            c.candidate_ref.as_ref().unwrap(),
            c.candidate_sha256.as_ref().unwrap(),
        )
        .unwrap(),
    )
    .unwrap();
    crate::candle_provenance::verify(run.to_str().unwrap(), &c.coordinate.path(), &candidate)
        .unwrap();
    assert_eq!(candidate.iter().map(|r| r.candle).collect::<Vec<_>>(),
        long_history().iter().map(|r| r.candle).collect::<Vec<_>>());
    assert!(candidate.iter().all(|r| r.price_basis == "adjusted"));
    assert!(std::fs::read_to_string(run.join("comparison.tsv"))
        .unwrap()
        .contains("백업 해시"));
    for path in snapshot(&run).keys().filter(|p| p.ends_with(".json")) {
        assert!(!std::fs::read_to_string(run.join(path))
            .unwrap()
            .contains("headers"));
    }
    let repeated = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    assert_eq!(repeated.candidates[0].candidate_sha256, c.candidate_sha256);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    server.abort();
}

#[tokio::test]
async fn p5f1_middle_failure_resume_keeps_spent_budget_and_pages() {
    let f = Fixture::new();
    let spec = spec("D", "20260101", "20260720");
    let rows = long_history();
    f.original(&spec.coordinates[0], &rows);
    let before = snapshot(&f.canonical);
    let (url, calls, server) = mock(&f, rows, 2).await;
    let first = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    assert_eq!(first.calls, 2);
    assert_eq!(first.candidates[0].pages.len(), 1);
    assert_eq!(first.candidates[0].termination, "page_fetch_failed");
    assert_eq!(first.candidates[0].consecutive_page_fetch_failures, 1);
    assert!(!first.candidates[0].comparison.eligible);
    let failure_path = f.staging.join(&spec.run_id).join("failures/0-2.json");
    let failure_bytes = std::fs::read_to_string(&failure_path).unwrap();
    assert!(!failure_bytes.contains("synthetic-private"));
    let evidence: Value = serde_json::from_str(&failure_bytes).unwrap();
    assert_eq!(evidence["coordinate"], json!(spec.coordinates[0]));
    assert_eq!(evidence["reservation"], 2);
    assert_eq!(evidence["cursor"], json!(first.candidates[0].cursor));
    assert!(chrono::DateTime::parse_from_rfc3339(evidence["observed_at"].as_str().unwrap()).is_ok());
    assert_eq!(evidence["failure"]["http_status"], 502);
    assert_eq!(evidence["failure"]["provider"]["http_status"], 500);
    assert_eq!(evidence["failure"]["provider"]["msg_cd"], "EGW00201");
    assert_eq!(evidence["failure"]["body_sha256"].as_str().unwrap().len(), 64);
    let resumed = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(failure_path).unwrap(), failure_bytes);
    assert_eq!(resumed.candidates[0].last_successful_call, Some(4));
    assert_eq!(resumed.candidates[0].consecutive_page_fetch_failures, 0);
    assert!(resumed.candidates[0].last_page_failure_class.is_none());
    assert_eq!(resumed.calls, 4);
    assert_eq!(resumed.remaining_calls, EXECUTION_CAP - 4);
    assert_eq!(resumed.candidates[0].remaining_calls, COORDINATE_CAP - 4);
    assert_eq!(resumed.candidates[0].pages.len(), 3);
    assert!(resumed.candidates[0].comparison.eligible);
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(snapshot(&f.canonical), before);
    let mut changed = spec.clone();
    changed.coordinates[0].target = "20260721".into();
    assert!(collect(&f.staging, &f.canonical, &url, &changed)
        .await
        .is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    server.abort();
}

#[tokio::test]
async fn permanent_page_fetch_failure_preserves_original_and_never_resends() {
    let f = Fixture::new();
    let spec = spec("D", "20260101", "20260720");
    f.original(&spec.coordinates[0], &long_history());
    let before = snapshot(&f.canonical);
    let app = axum::Router::new().fallback(|| async {
        (axum::http::StatusCode::BAD_GATEWAY, axum::Json(json!({
            "page_failure":{"http_status":500,"classification":"http","msg_cd":"EGW00201"},
            "error":"synthetic-private-text"
        })))
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for expected in 1..=3 {
        let m = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
        assert_eq!(m.calls, expected);
        assert_eq!(m.candidates[0].consecutive_page_fetch_failures, expected as u32);
    }
    server.abort();
    let repeated = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
    let c = &repeated.candidates[0];
    assert_eq!(repeated.calls, 3);
    assert_eq!(c.termination, "permanent_page_fetch_failed");
    assert_eq!(c.comparison.reasons, ["permanent_page_fetch_failed"]);
    assert!(!c.comparison.eligible);
    assert_eq!(c.failure_detail.as_deref(), Some("permanent_page_fetch_failed: http:500:EGW00201"));
    let status = operator::status(&f.staging, &spec.run_id).unwrap();
    assert_eq!(status["permanent_failure_count"], 1);
    let failure = &status["coordinate_failures"][0];
    assert_eq!(failure["coordinate"], json!(spec.coordinates[0]));
    assert_eq!(failure["permanent_failure"], true);
    assert!(failure["reason"].as_str().unwrap().contains("HTTP 500 · EGW00201"));
    assert!(!status.to_string().contains("synthetic-private"));
    let summaries = operator::coordinate_summaries(&f.staging, &spec.run_id).unwrap();
    let candidate = &summaries["coordinates"][0]["candidate"];
    assert_eq!(candidate["consecutive_page_fetch_failures"], 3);
    assert_eq!(candidate["last_page_failure_class"], "http:500:EGW00201");
    assert!(chrono::DateTime::parse_from_rfc3339(candidate["last_page_failure_at"].as_str().unwrap()).is_ok());
    let receipt = apply_coordinate(&f.staging, &f.canonical, &spec, 0).await.unwrap();
    assert_eq!(receipt.projection, "ineligible");
    assert_eq!(snapshot(&f.canonical), before);
}

#[tokio::test]
async fn p5f1_equal_count_and_endpoints_do_not_hide_missing_middle_date() {
    let f = Fixture::new();
    let spec = spec("D", "20260901", "20260904");
    f.original(
        &spec.coordinates[0],
        &[row("20260901"), row("20260902"), row("20260904")],
    );
    let (url, _, server) = mock(
        &f,
        vec![row("20260901"), row("20260903"), row("20260904")],
        0,
    )
    .await;
    let m = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    let result = &m.candidates[0].comparison;
    assert_eq!(result.original.first_date, result.candidate.first_date);
    assert_eq!(result.original.last_date, result.candidate.last_date);
    assert_eq!(
        result.original.rows_by_source.values().sum::<usize>(),
        result.candidate.rows_by_source.values().sum::<usize>()
    );
    assert!(!result.eligible);
    assert_eq!(result.missing_buckets, ["2026-09-02"]);
    assert_eq!(result.new_buckets, ["2026-09-03"]);
    assert!(result
        .reasons
        .contains(&"existing_dates_or_buckets_missing".into()));
    server.abort();
}

#[test]
fn p5f1_weekly_provider_labels_compare_by_bucket() {
    // Comparison still validates historical artifacts; new W requests are blocked.
    let result = compare(&spec("W", "20260907", "20260918").coordinates[0],
        &[row("20260911"), row("20260918")],
        &[row("20260907"), row("20260914")], true).unwrap();
    assert!(result.eligible, "{:?}", result.reasons);
    assert_ne!(result.original.first_date, result.candidate.first_date);
    assert_ne!(result.original.last_date, result.candidate.last_date);
    assert_eq!(result.original.first_bucket, result.candidate.first_bucket);
    assert_eq!(result.original.last_bucket, result.candidate.last_bucket);
    assert!(result.missing_buckets.is_empty());
    assert_eq!(result.overlap_count, 2);
}

#[tokio::test]
async fn u28b_reimport_period_requests_rejected_before_reservation_or_write() {
    let f = Fixture::new();
    let spec = spec("W", "20260907", "20260918");
    f.original(&spec.coordinates[0], &[row("20260907")]);
    let before = snapshot(&f.canonical);
    let (url, calls, server) = mock(&f, vec![], 0).await;
    assert!(collect(&f.staging, &f.canonical, &url, &spec).await
        .unwrap_err().to_string().contains("reimport_daily_only"));
    assert!(apply_coordinate(&f.staging, &f.canonical, &spec, 0).await
        .unwrap_err().to_string().contains("reimport_daily_only"));
    assert!(operator::requested_coordinate(&spec.coordinates[0], chrono::Utc::now())
        .unwrap_err().to_string().contains("reimport_daily_only"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(snapshot(&f.canonical), before);
    assert!(snapshot(&f.staging).is_empty());
    server.abort();
}

#[tokio::test]
async fn p5f1_missing_last_confirmed_bucket_is_rejected() {
    let f = Fixture::new();
    let spec = spec("D", "20260901", "20260902");
    // Existing history is fully preserved, so only the target requirement can
    // reject this completed response (Opus mutation M7).
    f.original(&spec.coordinates[0], &[row("20260901")]);
    let (url, _, server) = mock(&f, vec![row("20260901")], 0).await;
    let m = collect(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    let c = &m.candidates[0];
    assert_eq!(c.termination, "range_complete");
    assert!(c.comparison.missing_buckets.is_empty());
    assert!(!c.comparison.eligible);
    assert_eq!(c.comparison.reasons, ["last_confirmed_bucket_missing"]);
    server.abort();
}

#[tokio::test]
async fn reimport_integrity_failure_records_page_kind_and_date_without_prices() {
    let f = Fixture::new();
    let spec = spec("D", "20260901", "20260902");
    f.original(&spec.coordinates[0], &[row("20260901")]);
    let mut broken = row("20260902");
    broken.candle = Candle::new(broken.candle.ts, 100.0, 90.0, 110.0, 105.0, 10.0);
    let (url, _, server) = mock(&f, vec![row("20260901"), broken], 0).await;
    let m = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
    let c = &m.candidates[0];
    // Existing summary value stays exactly as u10-prep.py compares it.
    assert_eq!(c.comparison.reasons, ["candidate_integrity_or_proof_failed"]);
    let detail = c.failure_detail.as_deref().unwrap();
    assert!(detail.contains("candidate integrity failed"), "{detail}");
    assert!(detail.contains("page=0") && detail.contains("OhlcOutsideRange") && detail.contains("date=2026-09-02"), "{detail}");
    assert!(detail.contains("violations=1") && detail.chars().count() <= 512, "{detail}");
    assert!(!detail.contains("105") && !detail.contains("110"), "{detail}");
    server.abort();
}

#[tokio::test]
async fn reimport_immutable_collision_records_kind_without_local_paths() {
    let f = Fixture::new();
    let spec = spec("D", "20260901", "20260902");
    f.original(&spec.coordinates[0], &[row("20260901")]);
    let (url, _, server) = mock(&f, vec![row("20260901"), row("20260902")], 0).await;
    collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
    let run = f.staging.join(&spec.run_id);
    std::fs::write(run.join("candidates/0.csv"), "synthetic collision").unwrap();

    let failed = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
    let c = &failed.candidates[0];
    assert!(!c.comparison.eligible);
    assert_eq!(c.comparison.reasons, ["candidate_integrity_or_proof_failed"]);
    let detail = c.failure_detail.as_deref().unwrap();
    assert_eq!(detail, "candidate seal failed: immutable evidence collision");
    assert!(!detail.contains(f.root.to_str().unwrap()) && !detail.contains('/'), "{detail}");
    assert!(detail.chars().count() <= 512);

    let persisted: Manifest = serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(persisted.candidates[0].failure_detail.as_deref(), Some(detail));
    let response = operator::coordinate_status(&f.staging, &spec.run_id, 0, None).unwrap();
    let summaries = operator::coordinate_summaries(&f.staging, &spec.run_id).unwrap();
    assert_eq!(response["failure_detail"], json!(detail));
    assert_eq!(summaries["coordinates"][0]["failure_detail"], json!(detail));
    let public = operator::status(&f.staging, &spec.run_id).unwrap();
    assert_eq!(public["coordinate_failures"][0]["coordinate"], json!(spec.coordinates[0]));
    assert!(public["coordinate_failures"][0]["reason"].as_str().unwrap().contains("보관된 검사 자료"));
    server.abort();
}

// F2 fixtures use only synthetic files and the existing loopback F1 responder.
async fn p5f2_fixture(
    v2: bool,
) -> (
    Fixture,
    Arc<crate::series_ledger_store::StoreHandle>,
    RunSpec,
    crate::data_integrity_ledger::SeriesLedgerSeries,
) {
    use crate::data_integrity_ledger::{SeriesDateLedger, SeriesDateState};
    let f = Fixture::new();
    let owner = crate::series_ledger_store::test_owner(&f.canonical);
    let spec = spec("W", "20260907", "20260918");
    let c = &spec.coordinates[0];
    let root = f.canonical.to_str().unwrap();
    let old = crate::candle_provenance::attribute_with(
        root,
        &c.path(),
        &[
            row("20260904").candle,
            row("20260911").candle,
            row("20260918").candle,
        ],
        "W",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            raw_response: "{\"fixture\":\"old-fridays\"}".into(),
            response_hash: sha(b"{\"fixture\":\"old-fridays\"}"),
            ..Default::default()
        }],
    )
    .unwrap();
    let path = f.canonical.join(c.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // The CSV has already lost the oldest bucket, but the old ledger still
    // carries its observation. F2 must retire it without bypassing the missing-
    // bucket admission guard on the actual CSV/candidate comparison.
    std::fs::write(&path, old.iter().skip(1).map(Row::encode).collect::<String>()).unwrap();
    crate::data_integrity_ledger::apply_wal_rows(
        root,
        &c.path(),
        &old,
        None,
        &crate::series_ledger_store::legacy_write(root).unwrap(),
    )
    .unwrap();
    let ledger_path = f.canonical.join("candle-ingestion/series-date-ledger.json");
    let mut ledger: SeriesDateLedger =
        serde_json::from_slice(&std::fs::read(&ledger_path).unwrap()).unwrap();
    let series = &mut ledger.series[0];
    // Expected status follows the bucket calendar, including historical coverage.
    series.dates[0].attempt_count = 3;
    series.dates[0].request_hash = "expected-request".into();
    for (date, state, kind) in [
        ("20260908", SeriesDateState::Retry, "missing-evidence"),
        ("20260912", SeriesDateState::NoTrade, "holiday-evidence"),
    ] {
        let mut entry = series.dates[0].clone();
        entry.trading_date = date.into();
        entry.state = state;
        entry.observed_rows = 0;
        entry.observed_rows_hash.clear();
        entry.proof_id = format!("{kind}-proof");
        entry.proof_kind = kind.into();
        entry.last_error_class = Some("retained-evidence".into());
        series.dates.push(entry);
    }
    series
        .dates
        .sort_by(|a, b| a.trading_date.cmp(&b.trading_date));
    let before = series.clone();
    std::fs::write(&ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    if v2 {
        crate::series_ledger_store::test_materialize_physical(&f.canonical, &ledger);
    }
    let (url, _, server) = mock(&f, vec![row("20260907"), row("20260914")], 0).await;
    let m = collect_inner(&f.staging, &f.canonical, &url, &spec)
        .await
        .unwrap();
    server.abort();
    assert!(m.candidates[0].comparison.eligible);
    (f, owner, spec, before)
}

fn p5f2_series(
    f: &Fixture,
    owner: &Arc<crate::series_ledger_store::StoreHandle>,
    c: &Coordinate,
    v2: bool,
) -> crate::data_integrity_ledger::SeriesLedgerSeries {
    if v2 {
        owner
            .try_read_view()
            .unwrap()
            .coordinate(&c.path())
            .unwrap()
            .envelope
            .logical
            .clone()
    } else {
        let ledger: crate::data_integrity_ledger::SeriesDateLedger = serde_json::from_slice(
            &std::fs::read(f.canonical.join("candle-ingestion/series-date-ledger.json")).unwrap(),
        )
        .unwrap();
        ledger
            .series
            .into_iter()
            .find(|s| s.store_ref == c.path())
            .unwrap()
    }
}

fn p5f2_assert_projection(
    before: &crate::data_integrity_ledger::SeriesLedgerSeries,
    after: &crate::data_integrity_ledger::SeriesLedgerSeries,
) {
    use crate::data_integrity_ledger::SeriesDateState;
    // Friday and Monday labels now share slots. Keep a genuinely removed
    // older bucket to test observation retirement, rather than deleting the check.
    let removed = after
        .dates
        .iter()
        .find(|d| d.trading_date == "20260831")
        .unwrap();
    let old = before
        .dates
        .iter()
        .find(|d| d.trading_date == "20260831")
        .unwrap();
    assert_eq!(removed.state, SeriesDateState::Retry);
    assert_eq!(removed.observed_rows, 0);
    assert!(removed.proof_id.is_empty() && removed.observed_rows_hash.is_empty());
    assert_eq!(removed.proof_kind, "wal_replace_observation_removed");
    assert_eq!(
        (
            removed.expected,
            removed.attempt_count,
            &removed.calendar_proof_id,
            &removed.request_hash
        ),
        (
            old.expected,
            old.attempt_count,
            &old.calendar_proof_id,
            &old.request_hash
        )
    );
    // The old in-week Retry/NoTrade date aliases collapse into the replaced
    // bucket; they must not survive as independent stale observation slots.
    assert_eq!(after.dates.len(), 3);
    for date in ["20260907", "20260914"] {
        let old = before
            .dates
            .iter()
            .find(|d| d.trading_date == date)
            .unwrap();
        let new = after.dates.iter().find(|d| d.trading_date == date).unwrap();
        assert_eq!(new.state, SeriesDateState::Complete);
        assert_eq!(new.observed_rows, 1);
        assert!(!new.proof_id.is_empty() && !new.observed_rows_hash.is_empty());
        assert_ne!(new.observed_rows_hash, old.observed_rows_hash);
        assert_ne!(new.proof_id, old.proof_id);
        assert_eq!(new.proof_kind, "wal_commit");
    }
}

#[tokio::test]
async fn p5f2_backup_failure_prevents_wal_and_changes_zero_canonical_bytes() {
    let (f, _owner, spec, _) = p5f2_fixture(false).await;
    let before = snapshot(&f.canonical);
    // An existing backup is never overwritten, even when its bytes match.
    let attempt = f.staging.join("fixed-run/applications/0");
    std::fs::create_dir_all(&attempt).unwrap();
    std::fs::write(attempt.join("canonical.csv"), "prior-backup").unwrap();
    let err = apply_coordinate_inner(&f.staging, &f.canonical, &spec, 0)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("never overwritten"));
    assert_eq!(snapshot(&f.canonical), before);
    assert_eq!(
        std::fs::read_to_string(attempt.join("canonical.csv")).unwrap(),
        "prior-backup"
    );
    assert!(!attempt.join("receipt.json").exists());
}

#[tokio::test]
async fn p5f2_stale_original_hash_requires_recheck_without_wal() {
    let (f, _owner, spec, _) = p5f2_fixture(false).await;
    let path = f.canonical.join(spec.coordinates[0].path());
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.push(b'\n');
    std::fs::write(&path, bytes).unwrap();
    let before = snapshot(&f.canonical);
    let receipt = apply_coordinate_inner(&f.staging, &f.canonical, &spec, 0)
        .await
        .unwrap();
    assert_eq!(receipt.projection, "recheck_required");
    assert!(receipt.error.unwrap().contains("original hash changed"));
    assert!(receipt.wal_tx.is_none() && receipt.backup_ref.is_none());
    assert_eq!(snapshot(&f.canonical), before);
}

async fn p5f2_weekly_replace(v2: bool) {
    let (f, owner, spec, before) = p5f2_fixture(v2).await;
    let root = f.canonical.to_str().unwrap();
    let c = &spec.coordinates[0];
    let old = std::fs::read(f.canonical.join(c.path())).unwrap();
    let receipt = apply_coordinate_inner(&f.staging, &f.canonical, &spec, 0)
        .await
        .unwrap();
    assert_eq!(receipt.projection, "applied", "{:?}", receipt.error);
    assert!(receipt.wal_tx.is_some());
    assert_eq!(receipt.original_sha256, receipt.backup_sha256);
    let attempt = f.staging.join("fixed-run/applications/0");
    assert_eq!(std::fs::read(attempt.join("canonical.csv")).unwrap(), old);
    crate::candle_provenance::verify(
        attempt.to_str().unwrap(),
        &c.path(),
        &parse_csv(&old).unwrap(),
    )
    .unwrap();
    let after = p5f2_series(&f, &owner, c, v2);
    p5f2_assert_projection(&before, &after);
    crate::candle_wal::recover_all(root).unwrap();
    assert_eq!(after, p5f2_series(&f, &owner, c, v2));
    assert_eq!(
        sha(&std::fs::read(f.canonical.join(c.path())).unwrap()),
        receipt.candidate_sha256.unwrap()
    );
    for name in ["_update.json", "_progress.json"] {
        assert_eq!(
            std::fs::read_to_string(f.canonical.join("candle-store").join(name)).unwrap(),
            "{\"untouched\":true}"
        );
    }
}

#[tokio::test]
async fn p5f2_weekly_replace_legacy() {
    p5f2_weekly_replace(false).await;
}
#[tokio::test]
async fn p5f2_weekly_replace_v2() {
    p5f2_weekly_replace(true).await;
}

async fn p5f2_rename_faults(v2: bool) {
    // Exactly the two requested sides of the rename commit point.
    for after_rename in [false, true] {
        let (f, owner, spec, before) = p5f2_fixture(v2).await;
        let c = &spec.coordinates[0];
        let root = f.canonical.to_str().unwrap();
        let old = std::fs::read(f.canonical.join(c.path())).unwrap();
        if after_rename {
            crate::candle_wal::COMMIT_FAULT.with(|slot| {
                *slot.borrow_mut() = Some((
                    f.canonical.clone(),
                    crate::series_ledger_store::StoreError::new(
                        crate::series_ledger_store::ErrorKind::StorageUnavailable,
                        "F2 injected COMMIT failure",
                    ),
                ))
            });
        } else {
            crate::candle_wal::identity_cleanup::BEFORE_RENAME.with(|slot| slot.set(true));
        }
        let receipt = apply_coordinate_inner(&f.staging, &f.canonical, &spec, 0)
            .await
            .unwrap();
        assert_eq!(
            receipt.projection, "recovery_required",
            "{:?}",
            receipt.error
        );
        assert!(receipt.wal_tx.is_some());
        let canonical = f.canonical.join(c.path());
        let temp = canonical.with_file_name(format!(
            "{}.{}.tmp",
            canonical.file_name().unwrap().to_string_lossy(),
            receipt.wal_tx.as_ref().unwrap()
        ));
        let unrelated_temp = canonical.with_file_name("unrelated-tx.tmp");
        std::fs::write(&unrelated_temp, b"another transaction").unwrap();
        assert_eq!(temp.exists(), !after_rename);
        assert_eq!(p5f2_series(&f, &owner, c, v2), before);
        let actual = std::fs::read(f.canonical.join(c.path())).unwrap();
        if after_rename {
            assert_eq!(Some(sha(&actual)), receipt.candidate_sha256);
        } else {
            assert_eq!(actual, old);
        }
        // Drop/reopen the owner: replay has no in-memory replace-mode hint.
        drop(owner);
        let recovered = crate::series_ledger_store::open_owner(&f.canonical).unwrap();
        crate::candle_wal::recover_all(root).unwrap();
        assert!(!temp.exists(), "recovery must remove only its WAL tx temp");
        assert_eq!(
            std::fs::read(&unrelated_temp).unwrap(),
            b"another transaction"
        );
        let after = p5f2_series(&f, &recovered, c, v2);
        if after_rename {
            p5f2_assert_projection(&before, &after);
        } else {
            assert_eq!(after, before);
        }
        crate::candle_wal::recover_all(root).unwrap();
        assert_eq!(after, p5f2_series(&f, &recovered, c, v2));
        assert_eq!(
            std::fs::read(f.staging.join("fixed-run/applications/0/canonical.csv")).unwrap(),
            old
        );
    }
}
#[tokio::test]
async fn p5f2_rename_faults_legacy() {
    p5f2_rename_faults(false).await;
}
#[tokio::test]
async fn p5f2_rename_faults_v2() {
    p5f2_rename_faults(true).await;
}

// U28: new F3 operations remain testable with D; historical W replacement
// and recovery fixtures above remain W and never enter the public apply gate.
async fn p5f3_fixture() -> (Fixture, Arc<crate::series_ledger_store::StoreHandle>, RunSpec, ()) {
    let f = Fixture::new();
    let owner = crate::series_ledger_store::test_owner(&f.canonical);
    let spec = spec("D", "20260917", "20260918");
    f.original(&spec.coordinates[0], &[row("20260917"), row("20260918")]);
    let (url, _, server) = mock(&f, vec![row("20260917"), row("20260918")], 0).await;
    let m = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
    server.abort();
    assert!(m.candidates[0].comparison.eligible);
    (f, owner, spec, ())
}

// F3: a frozen basis and unrelated error.
fn p5f3_basis(f: &Fixture, spec: &RunSpec) -> (String, store_alias::UpdateProgress) {
    use crate::candle_store as s;
    let c = &spec.coordinates[0];
    let mut task = c.task();
    task.key = s::completed_key(&c.venue, &c.code, &c.period);
    let mut p = s::UpdateProgress {
        campaign_id: "p5f3-campaign".into(),
        target_date: "2026-09-18".into(),
        total: 2,
        done: 2,
        coordinate_revision: 7,
        ..Default::default()
    };
    let id = s::coordinate_id(&p, &task);
    let mut journal = kis_pages::Journal::new(&c.period, &c.start, &c.target).unwrap();
    journal.calls = 9;
    let manifest: Manifest =
        serde_json::from_slice(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap())
            .unwrap();
    journal.pending = Some(manifest.candidates[0].pages[0].clone());
    p.coordinates.insert(
        id.clone(),
        s::UpdateCoordinateState {
            campaign_id: p.campaign_id.clone(),
            venue: c.venue.clone(),
            symbol: c.code.clone(),
            timeframe: c.period.clone(),
            bucket_id: s::update_bucket_id(&p.target_date, &c.period),
            execution_state: s::UpdateExecutionState::Settled,
            last_error_class: "basis_mismatch".into(),
            last_error: "old scale".into(),
            ls_attempts: 3,
            kis_attempts: 2,
            kis_physical_calls: 9,
            kis_pages: Some(journal),
            ..Default::default()
        },
    );
    p.coordinates.insert(
        "unrelated".into(),
        s::UpdateCoordinateState {
            last_error_class: "provider_transient".into(),
            last_error: "keep".into(),
            kis_physical_calls: 4,
            ..Default::default()
        },
    );
    p.failures.insert(
        task.key.clone(),
        s::UpdateFailure {
            attempts: 5,
            last_error: "old scale".into(),
            ..Default::default()
        },
    );
    p.alerts.insert(
        "basis".into(),
        s::UpdateAlert {
            coordinate: id.clone(),
            error_class: "basis_mismatch".into(),
            count: 3,
            ..Default::default()
        },
    );
    p.alerts.insert(
        "other".into(),
        s::UpdateAlert {
            coordinate: id.clone(),
            error_class: "provider_transient".into(),
            count: 1,
            ..Default::default()
        },
    );
    s::save_update_progress(f.canonical.to_str().unwrap(), &p).unwrap();
    std::fs::write(
        f.canonical.join("candle-store/_progress.json"),
        serde_json::to_vec(&s::BackfillProgress::default()).unwrap(),
    )
    .unwrap();
    (id, p)
}
use crate::candle_store as store_alias;

#[tokio::test]
async fn bt160_u10_settle_releases_real_backfill_hold_and_no_requeue() {
    use crate::candle_store as s;
    let f = Fixture::new();
    let root = f.canonical.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&f.canonical);
    let master = f.canonical.join("shared/catalog/kr/symbols.json");
    std::fs::create_dir_all(master.parent().unwrap()).unwrap();
    std::fs::write(
        &master,
        serde_json::json!([{"code":"005930","name":"fixture-005930","market":"KOSPI"}]).to_string(),
    )
    .unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    let coordinate = spec("D", "19850101", "20260918").coordinates[0].clone();
    f.original(&coordinate, &[row("20260917"), row("20260918")]);
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| async move {
                let from = q.get("from").cloned().unwrap_or_default();
                let to = q.get("to").cloned().unwrap_or_default();
                let day = "20260918";
                let rows = if from.as_str() <= day && day <= to.as_str() {
                    vec![serde_json::json!({
                        "stck_bsop_date": day,
                        "stck_oprc": "50", "stck_hgpr": "51", "stck_lwpr": "49",
                        "stck_clpr": "50", "acml_vol": "5"
                    })]
                } else {
                    vec![]
                };
                let raw = serde_json::json!({
                    "rt_cd": "0", "msg_cd": "MCA00000", "msg1": "ok", "output2": rows
                })
                .to_string();
                axum::Json(serde_json::json!({
                    "request": {"from": from, "to": to},
                    "response": serde_json::from_str::<Value>(&raw).unwrap(),
                    "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                    "raw_response": raw,
                }))
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = Arc::new(crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.into(),
        gateway_internal_url: url,
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    crate::candle_store::run_backfill(
        state,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        false,
    )
    .await;
    server.abort();
    let progress: s::BackfillProgress = serde_json::from_slice(
        &std::fs::read(f.canonical.join("candle-store/_progress.json")).unwrap(),
    )
    .unwrap();
    let key = s::completed_key("krx", "005930", "D");
    let hold = progress
        .basis_markers
        .get(&key)
        .expect("real backfill path must persist a D hold");
    assert!(!hold.bucket_id.is_empty(), "real hold must record its bucket_id");
    let bucket = hold.bucket_id.trim();
    let bucket = bucket.strip_prefix("D:").unwrap_or(bucket);
    let target = bucket.replace('-', "");
    let settle_coord = Coordinate {
        venue: "krx".into(),
        period: "D".into(),
        code: "005930".into(),
        start: "19850101".into(),
        target: target.clone(),
        path: None,
    };
    let settlement = f.staging.join("bt160-backfill-settle.json");
    let manifest_hash = "a".repeat(64);
    let pending = || {
        serde_json::json!({
            "manifest_sha256": manifest_hash.clone(),
            "campaign_id": "",
            "coordinate_revision": 0,
            "basis": [],
            "result": "pending"
        })
        .to_string()
    };
    std::fs::write(&settlement, pending()).unwrap();
    let short = Coordinate {
        start: "20260917".into(),
        ..settle_coord.clone()
    };
    operator::settle(root, &settlement, &short, "applied").unwrap();
    let after_short: s::BackfillProgress = serde_json::from_slice(
        &std::fs::read(f.canonical.join("candle-store/_progress.json")).unwrap(),
    )
    .unwrap();
    assert!(
        after_short.basis_markers.contains_key(&key),
        "short candidate must not release a deep-history backfill hold"
    );
    assert!(
        !after_short.completed.contains(&key),
        "a hold that remains must not be marked backfill completed"
    );
    std::fs::write(&settlement, pending()).unwrap();
    operator::settle(root, &settlement, &settle_coord, "applied").unwrap();
    let after: s::BackfillProgress = serde_json::from_slice(
        &std::fs::read(f.canonical.join("candle-store/_progress.json")).unwrap(),
    )
    .unwrap();
    assert!(
        !after.basis_markers.contains_key(&key),
        "real-path backfill hold must be released by U10 settle"
    );
    assert!(after.completed.contains(&key));
    assert_eq!(s::basis_reimport::safety_net_once(root).unwrap(), 0);
}

#[tokio::test]
async fn u10_runtime_apply_recovers_only_its_coordinate_v2() {
    use crate::series_ledger_store::paths::READ_TRACE;
    let (f, owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap();
    let other = "candle-store/krx/D/000660.csv";
    let other_path = f.canonical.join(other);
    let rows = crate::candle_provenance::attribute_with(root, other,
        &[row("20260917").candle], "D", vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(), endpoint_tr: "t8451".into(),
            raw_response: "{}".into(), response_hash: sha(b"{}"), ..Default::default()
        }]).unwrap();
    crate::candle_wal::merge(&owner.try_legacy_write().unwrap(), root, &other_path,
        rows, "D", crate::candle_wal::MergeMode::Upsert).unwrap();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(&f.canonical, &logical);
    let other_wal = crate::candle_wal::wal_path(root, other);
    let before = [std::fs::read(&other_path).unwrap(), std::fs::read(&other_wal).unwrap()];
    let other_payload = owner.try_read_view().unwrap()
        .metadata_entry(other).unwrap().unwrap().payload_ref;
    let run = f.staging.join(&spec.run_id);
    let manifest = std::fs::read(run.join("manifest.json")).unwrap();
    let hash = sha(&manifest);
    READ_TRACE.with(|reads| reads.borrow_mut().clear());
    let result = operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash).await.unwrap();
    assert_eq!(result["results"][0]["status"], "applied");
    assert!(READ_TRACE.with(|reads| !reads.borrow().contains(&other_payload)),
        "runtime apply recovered an unrelated coordinate");
    assert_eq!(before, [std::fs::read(&other_path).unwrap(), std::fs::read(&other_wal).unwrap()]);
    assert_eq!(std::fs::read(run.join("manifest.json")).unwrap(), manifest);
    let again = operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash).await.unwrap();
    assert_eq!(again["results"][0]["deduplicated"], true);
}

#[tokio::test]
async fn p5f3_commit_then_state_failure_recovery_no_reapply() {
    let (f, _owner, spec, _) = p5f2_fixture(false).await;
    let root = f.canonical.to_str().unwrap();
    let (id, before) = p5f3_basis(&f, &spec);
    let manifest_path = f.staging.join("fixed-run/manifest.json");
    let manifest_before = std::fs::read(&manifest_path).unwrap();
    let hash = sha(&manifest_before);
    // Reconstruct an already-authorized pre-U28 W commit. New operational
    // apply rejects W; startup recovery must still finish this saved intent.
    let settlement = f.staging.join("fixed-run/settlement-0.json");
    let captured = operator::capture(root, &spec.coordinates[0], &hash).unwrap();
    std::fs::write(&settlement, serde_json::to_vec(&captured).unwrap()).unwrap();
    let receipt = apply_coordinate_inner(&f.staging, &f.canonical, &spec, 0).await.unwrap();
    assert_eq!(receipt.projection, "applied");
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = Some(root.into()));
    let err = operator::settle(root, &settlement, &spec.coordinates[0], "applied").unwrap_err();
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = None);
    assert!(err.to_string().contains("state save failure"));
    let wal_before = snapshot(&f.canonical)
        .into_iter()
        .filter(|(p, _)| p.contains("wal") || p.ends_with(".csv"))
        .collect::<BTreeMap<_, _>>();
    // Recovery's production parent is a sibling of canonical. Point that sibling
    // at the already-created fixture staging by moving this fixture only.
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    crate::candle_wal::recover_all(root).unwrap();
    operator::recover(root).unwrap();
    operator::recover(root).unwrap();
    let after = store_alias::current_update_progress(root);
    let state = &after.coordinates[&id];
    assert_eq!(state.last_error_class, "");
    assert_eq!(
        state.coverage_state,
        store_alias::UpdateCoverageState::CompleteKis
    );
    assert_eq!(
        (
            state.ls_attempts,
            state.kis_attempts,
            state.kis_physical_calls
        ),
        (3, 2, 9)
    );
    let journal = state.kis_pages.as_ref().unwrap();
    assert!(journal.pending.is_none());
    assert_eq!(journal.calls, 9);
    assert_eq!(journal.cursor.termination, Some(Termination::RangeComplete));
    assert_eq!(
        serde_json::to_value(&after.coordinates["unrelated"]).unwrap(),
        serde_json::to_value(&before.coordinates["unrelated"]).unwrap()
    );
    assert!(!after.alerts.contains_key("basis") && after.alerts.contains_key("other"));
    assert_eq!(after.failures["krx:005930:W"].attempts, 5);
    assert!(store_alias::load_progress(root)
        .completed
        .contains("krx:005930:W"));
    assert_eq!(
        std::fs::read(sibling.join("fixed-run/manifest.json")).unwrap(),
        manifest_before,
        "inspection budget/requests unchanged"
    );
    let wal_after = snapshot(&f.canonical)
        .into_iter()
        .filter(|(p, _)| p.contains("wal") || p.ends_with(".csv"))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        wal_before, wal_after,
        "no second Replace; recovery has no broker transport"
    );
    let report: Value = serde_json::from_slice(
        &std::fs::read(sibling.join("fixed-run/settlement-0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(report["basis"][0]["state"]["last_error"], "old scale");
}

#[tokio::test]
async fn p5f3_reject_binding_busy_and_open_bucket() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    p5f3_basis(&f, &spec);
    let root = f.canonical.to_str().unwrap();
    let hash = sha(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap());
    for (id, h) in [
        ("../wrong", hash.as_str()),
        ("unknown", hash.as_str()),
        (
            spec.run_id.as_str(),
            "0000000000000000000000000000000000000000000000000000000000000000",
        ),
    ] {
        assert!(operator::apply(&f.staging, &f.canonical, id, h)
            .await
            .is_err());
    }
    let writer = store_alias::collection_gate::writer(root).unwrap();
    assert!(
        operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
            .await
            .unwrap_err()
            .to_string()
            .contains("writer_busy")
    );
    drop(writer);
    let slot = store_alias::collection_gate::try_enter(root, "W", 4, 4).unwrap();
    assert!(
        operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
            .await
            .is_err()
    );
    drop(slot);
    let permit = crate::series_ledger_store::runtime_write(root).unwrap();
    assert!(store_alias::collection_gate::maintenance(root).is_err());
    drop(permit);
    let maintenance = store_alias::collection_gate::maintenance(root).unwrap();
    assert!(store_alias::collection_gate::writer(&format!("{root}/../canonical")).is_err());
    assert!(store_alias::collection_gate::try_enter(root, "W", 4, 4).is_none());
    assert!(crate::series_ledger_store::runtime_write(root).is_err());
    assert!(store_alias::merge_write(root, "krx", "W", "005930", &[])
        .await
        .unwrap_err()
        .to_string()
        .contains("maintenance_busy"));

    drop(maintenance);
    let now = chrono::DateTime::parse_from_rfc3339("2026-09-18T00:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    assert!(operator::requested_coordinate(&spec.coordinates[0], now).is_ok());
    assert!(!f.staging.join("fixed-run/applications").exists());
}

#[tokio::test]
async fn p5f3_recovery_preserves_new_revision_and_pre_wal_is_unapplied() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap();
    let (id, mut before) = p5f3_basis(&f, &spec);
    let run = f.staging.join("fixed-run");
    let bytes = std::fs::read(run.join("manifest.json")).unwrap();
    let hash = sha(&bytes);
    let m: Manifest = serde_json::from_slice(&bytes).unwrap();
    let s = operator::capture(root, &spec.coordinates[0], &hash).unwrap();
    let path = run.join("settlement-0.json");
    std::fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        // The intent still exists, but no attempt has failed (B2/E4).
        "not_started"
    );
    // A tx-less recovery_required receipt with orphan proofs is not a commit.
    let attempt = run.join("applications/0");
    std::fs::create_dir_all(&attempt).unwrap();
    let receipt = ApplyReceipt {
        run_id: spec.run_id.clone(),
        coordinate: spec.coordinates[0].clone(),
        manifest_sha256: hash.clone(),
        original_sha256: m.candidates[0].original_sha256.clone(),
        candidate_sha256: m.candidates[0].candidate_sha256.clone(),
        backup_ref: None,
        backup_sha256: None,
        wal_tx: None,
        projection: "recovery_required".into(),
        error: None,
    };
    std::fs::write(
        attempt.join("receipt.json"),
        serde_json::to_vec(&receipt).unwrap(),
    )
    .unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "not_applied"
    );
    operator::settle(root, &path, &spec.coordinates[0], "not_applied").unwrap();
    assert_eq!(
        store_alias::current_update_progress(root).coordinates[&id].last_error,
        "old scale"
    );
    // A fresh settlement intent cannot clear a newer error/revision.
    std::fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
    before.coordinate_revision += 1;
    before.coordinates.get_mut(&id).unwrap().last_error = "new basis".into();
    store_alias::save_update_progress(root, &before).unwrap();
    operator::settle(root, &path, &spec.coordinates[0], "applied").unwrap();
    assert_eq!(
        store_alias::current_update_progress(root).coordinates[&id].last_error,
        "new basis"
    );
    // A purported committed image which differs from the candidate raises alarm.
    std::fs::write(
        f.canonical.join(spec.coordinates[0].path()),
        "different image",
    )
    .unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "binding_alarm"
    );
}

// E1: a later ordinary write must only defer this run, across repeated restarts.
#[tokio::test]
async fn p5f3_f1_e1_binding_alarm_does_not_block_writers() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap();
    p5f3_basis(&f, &spec);
    let hash = sha(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap());
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = Some(root.into()));
    assert!(
        operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
            .await
            .is_err()
    );
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = None);
    let csv = f.canonical.join(spec.coordinates[0].path());
    let mut bytes = std::fs::read(&csv).unwrap();
    bytes.extend_from_slice(b"\n");
    std::fs::write(&csv, &bytes).unwrap();
    // The live apply path also keeps the intent pending and releases writers.
    let live = operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
        .await
        .unwrap();
    assert_eq!(live["results"][0]["status"], "binding_alarm");
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    for _ in 0..3 {
        operator::recover(root).unwrap();
        assert!(crate::series_ledger_store::runtime_write(root).is_ok());
        assert!(store_alias::collection_gate::writer(root).is_ok());
    }
    let saved: Value = serde_json::from_slice(
        &std::fs::read(sibling.join("fixed-run/settlement-0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["result"], "pending");
    assert_eq!(std::fs::read(csv).unwrap(), bytes);
}

// E2: inspect-only artifacts have no settlement work and no startup veto.
#[tokio::test]
async fn p5f3_f1_e2_inspect_only_root_mismatch_is_ignored() {
    let (f, _owner, _, _) = p5f3_fixture().await;
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    let path = sibling.join("fixed-run/manifest.json");
    let mut m: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    m["canonical_root"] = json!("/elsewhere/data");
    std::fs::write(path, serde_json::to_vec(&m).unwrap()).unwrap();
    operator::recover(f.canonical.to_str().unwrap()).unwrap();
    assert!(crate::series_ledger_store::runtime_write(f.canonical.to_str().unwrap()).is_ok());
}

// E4 plus server ownership: abandoned lock waits reuse this run and its budget.
#[tokio::test]
async fn p5f3_f1_e4_cancelled_wait_resumes_in_detached_server_task() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    p5f3_basis(&f, &spec);
    let run = f.staging.join("fixed-run");
    let manifest_bytes = std::fs::read(run.join("manifest.json")).unwrap();
    let hash = sha(&manifest_bytes);
    let m: Manifest = serde_json::from_slice(&manifest_bytes).unwrap();
    let lock = crate::backfill_util::file_lock(&run.join("manifest.json"));
    let held = lock.lock().await;
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(50),
        operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
    )
    .await
    .is_err());
    assert!(run.join("settlement-0.json").exists());
    assert!(!run.join("applications/0").exists());
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "not_started"
    );
    // Dropping the request-owned handle must not cancel the server-owned task.
    drop(
        operator::start_apply(
            f.staging.clone(),
            f.canonical.clone(),
            spec.run_id.clone(),
            hash.clone(),
            None,
        )
        .unwrap(),
    );
    tokio::task::yield_now().await;
    drop(held);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while std::fs::read(run.join("application-result.json")).ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_none_or(|v| v["application"] == "applying")
            || crate::backfill_util::file_lock(&run.join("operator-lock")).try_lock().is_err() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let outcome: Value =
        serde_json::from_slice(&std::fs::read(run.join("application-result.json")).unwrap()).unwrap();
    assert_eq!(outcome["application"], "complete", "{outcome}");
    assert_eq!(outcome["outcome"]["results"][0]["status"], "applied");
    assert_eq!(
        std::fs::read(run.join("manifest.json")).unwrap(),
        manifest_bytes,
        "no new inspection/budget"
    );
    assert_eq!(
        sha(&std::fs::read(f.canonical.join(spec.coordinates[0].path())).unwrap()),
        m.candidates[0].candidate_sha256.clone().unwrap()
    );
    let third = operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
        .await
        .unwrap();
    assert_eq!(third["results"][0]["deduplicated"], true);
}

// M-a: another symbol's basis must survive this coordinate's successful apply.
#[tokio::test]
async fn p5f3_f1_preserves_other_coordinate_basis() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    let (id, mut p) = p5f3_basis(&f, &spec);
    let mut other = spec.coordinates[0].clone();
    other.code = "000660".into();
    let mut task = other.task();
    task.key = store_alias::completed_key(&other.venue, &other.code, &other.period);
    let other_id = store_alias::coordinate_id(&p, &task);
    let mut state = p.coordinates[&id].clone();
    state.symbol = other.code;
    p.coordinates.insert(other_id.clone(), state.clone());
    p.frozen_tasks.push(task);
    let root = f.canonical.to_str().unwrap();
    // frozen_tasks is memory-only: persist the other basis task so M-a reaches
    // actual settlement instead of failing on an unavailable task revision.
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &p.frozen_tasks).unwrap();
    store_alias::save_update_progress(root, &p).unwrap();
    let hash = sha(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap());
    operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
        .await
        .unwrap();
    let after = store_alias::current_update_progress(root);
    assert_eq!(
        serde_json::to_value(&after.coordinates[&other_id]).unwrap(),
        serde_json::to_value(state).unwrap()
    );
    assert_eq!(after.coordinates[&id].last_error_class, "");
}

// M-b: reach the apply entry itself; a helper-only assertion misses removed wiring.
#[tokio::test]
async fn p5f3_f1_apply_rejects_changed_request_proof() {
    let (f, _owner, _, _) = p5f3_fixture().await;
    let path = f.staging.join("fixed-run/manifest.json");
    let mut m: Manifest = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    m.candidates[0].coordinate.target = "99991231".into();
    std::fs::write(&path, serde_json::to_vec(&m).unwrap()).unwrap();
    let hash = sha(&std::fs::read(&path).unwrap());
    let error = operator::apply(&f.staging, &f.canonical, "fixed-run", &hash)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("page proof/cursor chain mismatch"),
        "{error:#}"
    );
    assert!(!f.staging.join("fixed-run/settlement-0.json").exists());
}

#[tokio::test]
async fn kis_reimport_u28e_acknowledge_orphan_is_run_bound() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap();
    p5f3_basis(&f, &spec);
    let run = f.staging.join(&spec.run_id);
    let hash = sha(&std::fs::read(run.join("manifest.json")).unwrap());
    let captured = operator::capture(root, &spec.coordinates[0], &hash).unwrap();
    std::fs::write(run.join("settlement-0.json"), serde_json::to_vec(&captured).unwrap()).unwrap();
    std::fs::create_dir_all(run.join("applications/0")).unwrap();
    let before = snapshot(&f.canonical);
    assert_eq!(operator::status(&f.staging, &spec.run_id).unwrap()["unsettled"][0]["reason"], "attempt_without_receipt");
    assert!(operator::acknowledge(&f.staging, &f.canonical, &spec.run_id, &"0".repeat(64), "pre-WAL interruption checked").is_err());
    assert!(operator::acknowledge(&f.staging, &f.canonical, &spec.run_id, &hash, "").is_err());
    let second = f.staging.join("other-run");
    std::fs::create_dir_all(&second).unwrap();
    // M6: use a valid second run, so broad recovery would write its result.
    let mut other: Manifest = serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    other.spec.run_id = "other-run".into();
    let body = serde_json::to_vec(&other).unwrap();
    std::fs::write(second.join("manifest.json"), &body).unwrap();
    let other_captured = operator::capture(root, &spec.coordinates[0], &sha(&body)).unwrap();
    std::fs::write(second.join("settlement-0.json"), serde_json::to_vec(&other_captured).unwrap()).unwrap();
    let other_before = snapshot(&second);
    // M9: a changed canonical cannot prove an orphan was not applied.
    let canonical = f.canonical.join(spec.coordinates[0].path());
    let original = std::fs::read(&canonical).unwrap();
    std::fs::write(&canonical, b"changed canonical").unwrap();
    let rejected = operator::acknowledge(&f.staging, &f.canonical, &spec.run_id, &hash, "checked").unwrap();
    assert_eq!(rejected[0]["status"], "binding_alarm");
    assert!(rejected[0]["reason"].as_str().unwrap().contains("cannot be proven not applied"));
    assert_eq!(operator::status(&f.staging, &spec.run_id).unwrap()["unsettled"].as_array().unwrap().len(), 1);
    std::fs::write(&canonical, original).unwrap();
    let result = operator::acknowledge(&f.staging, &f.canonical, &spec.run_id, &hash, "pre-WAL interruption checked").unwrap();
    assert_eq!(result[0]["status"], "not_applied");
    assert_eq!(operator::status(&f.staging, &spec.run_id).unwrap()["unsettled"], json!([]));
    assert_eq!(snapshot(&second), other_before, "ack must not recover another valid run");
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    assert!(!operator::summary(root).unwrap().to_string().contains("pre-WAL interruption checked"));
    assert_eq!(operator::status(&sibling, &spec.run_id).unwrap()["acknowledgement"]["reason"], "pre-WAL interruption checked");
    assert_eq!(snapshot(&f.canonical), before, "ack cannot replace canonical or reset budgets");
    assert!(!operator::valid_id("period-reset"));
}

#[tokio::test]
async fn kis_reimport_u28e_first_alarm_does_not_skip_later_settlement() {
    let (f, _owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap();
    let (id, _) = p5f3_basis(&f, &spec);
    let run = f.staging.join(&spec.run_id);
    let mut m: Manifest = serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    let mut receipt = apply_coordinate(&f.staging, &f.canonical, &spec, 0).await.unwrap();
    std::fs::rename(run.join("applications/0"), run.join("applications/1")).unwrap();
    std::fs::create_dir(run.join("applications/0")).unwrap();
    m.candidates.push(m.candidates[0].clone());
    m.spec.coordinates.push(m.spec.coordinates[0].clone());
    std::fs::write(run.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    let hash = sha(&std::fs::read(run.join("manifest.json")).unwrap());
    receipt.manifest_sha256 = hash.clone();
    std::fs::write(run.join("applications/1/receipt.json"), serde_json::to_vec(&receipt).unwrap()).unwrap();
    let captured = operator::capture(root, &spec.coordinates[0], &hash).unwrap();
    for i in 0..2 { std::fs::write(run.join(format!("settlement-{i}.json")), serde_json::to_vec(&captured).unwrap()).unwrap(); }
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    operator::recover(root).unwrap();
    let status = operator::status(&sibling, &spec.run_id).unwrap();
    assert_eq!(status["applications"][0]["reason"], "attempt_without_receipt");
    assert_eq!(status["applications"][1]["settlement"]["result"], "settled");
    assert_eq!(store_alias::current_update_progress(root).coordinates[&id].last_error_class, "");
}

// Same deep-run fixture for the two response boundaries; no live broker calls.
async fn u28e_f2_deep_run() -> (Fixture, Arc<crate::series_ledger_store::StoreHandle>, RunSpec) {
    let (f, owner, spec, _) = p5f3_fixture().await;
    let run = f.staging.join(&spec.run_id);
    let mut m: Manifest = serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    let mut candidate = m.candidates[0].clone();
    candidate.pages = vec![candidate.pages[0].clone(); 50];
    m.candidates = vec![candidate; 101];
    m.spec.coordinates = vec![spec.coordinates[0].clone(); 101];
    save(&run, &m).unwrap();
    let hash = sha(&std::fs::read(run.join("manifest.json")).unwrap());
    let settlement = operator::capture(f.canonical.to_str().unwrap(), &spec.coordinates[0], &hash).unwrap();
    for i in 0..101 {
        std::fs::write(run.join(format!("settlement-{i}.json")), serde_json::to_vec(&settlement).unwrap()).unwrap();
    }
    (f, owner, spec)
}

#[tokio::test]
async fn kis_reimport_u28e_f2_public_summary_size_bound() {
    let (f, _owner, spec) = u28e_f2_deep_run().await;
    let run = f.staging.join(&spec.run_id);
    let manifest_bytes = std::fs::metadata(run.join("manifest.json")).unwrap().len();
    assert!(manifest_bytes > 4 * 1024 * 1024);
    std::fs::write(run.join("application-result.json"), json!({"application":"failed","error":"private cause"}).to_string()).unwrap();
    std::fs::rename(&f.staging, f.root.join("canonical-kis-reimport")).unwrap();
    let summary = operator::summary(f.canonical.to_str().unwrap()).unwrap();
    let bytes = serde_json::to_vec(&summary).unwrap();
    assert!(bytes.len() < 16 * 1024);
    assert_eq!(summary[0]["coordinate_count"], 101);
    assert_eq!(summary[0]["application_result"], "failed");
    assert_eq!(summary[0]["applying"], false);
    assert_eq!(summary[0]["unsettled_count"], 101);
    assert_eq!(summary[0]["unsettled_reason_counts"]["settlement_pending"], 101);
    assert_eq!(summary[0]["unsettled"], json!([]));
    assert_eq!(summary[0]["unsettled_omitted"], true);
    for key in ["manifest", "applications", "spec", "acknowledgement"] {
        assert!(summary[0].get(key).is_none());
    }
    assert!(!String::from_utf8(bytes.clone()).unwrap().contains("private cause"));
    println!("u28e_f2 public_bytes={} manifest_bytes={manifest_bytes}", bytes.len());
}

#[tokio::test]
async fn kis_reimport_u28e_f2_authenticated_detail_size_bound() {
    let (f, _owner, spec) = u28e_f2_deep_run().await;
    let run = f.staging.join(&spec.run_id);
    let hash = sha(&std::fs::read(run.join("manifest.json")).unwrap());
    let error = "synthetic failure ".repeat(200);
    std::fs::write(run.join("application-result.json"), json!({"application":"failed","error":error,
        "outcome":{"results":vec![json!({"status":"failed","diagnostic":"x".repeat(2000)});1000]}}).to_string()).unwrap();
    let detail = operator::status(&f.staging, &spec.run_id).unwrap();
    let bytes = serde_json::to_vec(&detail).unwrap();
    assert!(bytes.len() < 1024 * 1024);
    assert_eq!(detail["artifact_sha256"], hash);
    assert_eq!(detail["application_result"]["application"], "failed");
    assert!(detail["application_result"]["error"]["message"].as_str().unwrap().starts_with("synthetic failure"));
    assert_eq!(detail["application_result"]["error"]["truncated"], true);
    assert_eq!(detail["unsettled_count"], 101);
    assert!(detail.get("manifest").is_none());
    let coordinate = operator::coordinate_status(&f.staging, &spec.run_id, 100, Some(49)).unwrap();
    assert_eq!(coordinate["artifact_sha256"], hash);
    assert_eq!(coordinate["coordinate"], json!(spec.coordinates[0]));
    assert_eq!(coordinate["page_count"], 50);
    assert_eq!(coordinate["candidate"]["pages"], json!([]));
    assert!(coordinate["page"].is_object() && coordinate["page"].get("omitted").is_none());
    assert_eq!(coordinate["settlement"]["result"], "pending");
    let coordinate_bytes = serde_json::to_vec(&coordinate).unwrap().len();
    assert!(coordinate_bytes < 1024 * 1024);
    println!("u28e_f2 detail_bytes={} coordinate_page_bytes={coordinate_bytes}", bytes.len());
}

#[tokio::test]
async fn u10_alpha_and_index_daily_replace_preserve_mixed_original_and_dates() {
    for (venue, code, basis) in [("krx", "0000D0", "adjusted"), ("index/krx", "001", "provider_official")] {
        let f = Fixture::new();
        let _owner = crate::series_ledger_store::test_owner(&f.canonical);
        let mut spec = spec("D", "20260101", "20260720");
        spec.coordinates[0].venue = venue.into();
        spec.coordinates[0].code = code.into();
        let c = &spec.coordinates[0];
        operator::requested_coordinate(c, chrono::Utc::now()).unwrap();
        let mut old = long_history();
        let attributed = crate::candle_provenance::attribute_with(f.canonical.to_str().unwrap(), &c.path(),
            &[old[0].candle], "D", vec![crate::candle_ingestion::ProviderProof {
                provider:"ls".into(), endpoint_tr: "t8419".into(), raw_response:"{}".into(),
                response_hash:sha(b"{}"), ..Default::default()
            }]).unwrap();
        old[0] = attributed[0].clone();
        let path = f.canonical.join(c.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = old.iter().map(Row::encode).collect::<String>();
        std::fs::write(&path, &original).unwrap();
        let (url, calls, server) = mock(&f, long_history(), 0).await;
        let m = collect(&f.staging, &f.canonical, &url, &spec).await.unwrap();
        server.abort();
        assert!(m.candidates[0].comparison.eligible, "{:?}", m.candidates[0].comparison.reasons);
        assert_eq!(m.candidates[0].comparison.original.rows_by_source["ls"], 1);
        assert_eq!(m.candidates[0].comparison.original.rows_by_source["legacy_unattributed"], 200);
        assert_eq!(calls.load(Ordering::SeqCst), if venue == "index/krx" {5} else {3});
        let receipt = apply_coordinate(&f.staging, &f.canonical, &spec, 0).await.unwrap();
        assert_eq!(receipt.projection, "applied", "{:?}", receipt.error);
        assert_eq!(std::fs::read_to_string(f.staging.join("fixed-run/applications/0/canonical.csv")).unwrap(), original);
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 201);
        assert!(rows.iter().all(|r| r.source == "kis" && r.price_basis == basis));
        crate::candle_provenance::verify(f.canonical.to_str().unwrap(), &c.path(), &rows).unwrap();
        assert!(!compare(c, &old, &rows[1..], true).unwrap().eligible);
    }
    assert_eq!(crate::candle_ingestion_fetch::kis_index_code("101").unwrap(), "2001");
    assert_eq!(crate::candle_ingestion_fetch::kis_index_code("301").unwrap(), "1001");
}

#[test]
fn u10_f6_failure_metadata_and_summary_cost() {
    let error = kis_pages::PageFetchFailure::new("parse", Some(200), Some("17"), Some(b"not JSON synthetic-private\xff"));
    let saved = serde_json::to_value(&error).unwrap();
    assert_eq!(saved["classification"], "parse");
    assert_eq!(saved["body_sha256"], sha(b"not JSON synthetic-private\xff"));
    assert_eq!(saved["retry_after"], "17");
    assert!(!saved.to_string().contains("synthetic-private"));
    assert_eq!(super::super::retry_after_seconds(&error.to_string()), Some(17));
    let error = kis_pages::PageFetchFailure::new("transport", None, Some("synthetic-private"), None);
    assert!(serde_json::to_value(error).unwrap()["retry_after"].is_null());

    let f = Fixture::new();
    let mut spec = spec("D", "20260101", "20260102");
    spec.coordinates = (0..12).map(|i| Coordinate { code: format!("{i:06}"), ..spec.coordinates[0].clone() }).collect();
    for c in &spec.coordinates { f.original(c, &[row("20260101")]); }
    let run = f.staging.join(&spec.run_id);
    std::fs::create_dir(&run).unwrap();
    let m = initialize(&run, &f.canonical, &spec).unwrap();
    save(&run, &m).unwrap();
    let bytes_before = std::fs::read(run.join("manifest.json")).unwrap();
    // Legacy v2 input omits the additive field, and remains byte-for-byte intact.
    assert!(!String::from_utf8_lossy(&bytes_before).contains("last_successful_call"));
    let start = std::time::Instant::now();
    let old: Vec<_> = (0..12).map(|i| operator::coordinate_status(&f.staging, &spec.run_id, i, None).unwrap()).collect();
    let before = start.elapsed();
    let start = std::time::Instant::now();
    let batch = operator::coordinate_summaries(&f.staging, &spec.run_id).unwrap();
    let after = start.elapsed();
    for (i, detail) in old.iter().enumerate() {
        for key in ["run_id", "artifact_sha256", "index", "coordinate", "eligible", "failure_summary"] {
            assert_eq!(detail[key], batch["coordinates"][i][key]);
        }
        assert_eq!(batch["coordinates"][i]["candidate"]["calls"], detail["candidate"]["calls"]);
    }
    assert_eq!(std::fs::read(run.join("manifest.json")).unwrap(), bytes_before);
    println!("u10_f6 manifest_bytes={} coordinates=12 full_parses_before=12 full_parses_after=1 elapsed_before_us={} elapsed_after_us={}", bytes_before.len(), before.as_micros(), after.as_micros());
}

#[tokio::test]
async fn btfeat_stop_preserves_budget_and_same_run_resumes() {
    let f = Fixture::new();
    let spec = spec("D", "20260101", "20260720");
    let rows=long_history(); f.original(&spec.coordinates[0], &rows);
    let before=snapshot(&f.canonical);
    let (url,calls,server)=mock(&f,rows,2).await;
    let first=collect(&f.staging,&f.canonical,&url,&spec).await.unwrap();
    let run=f.staging.join(&spec.run_id);
    operator::request_stop(&run).unwrap();
    let spent=calls.load(Ordering::SeqCst);
    assert_eq!(collect(&f.staging,&f.canonical,&url,&spec).await.unwrap_err().to_string(),"operator_stop_requested");
    assert_eq!(calls.load(Ordering::SeqCst),spent);
    assert_eq!(snapshot(&f.canonical),before);
    let stopped=operator::status(&f.staging,&spec.run_id).unwrap();
    assert_eq!(stopped["stopped"],true);
    assert_eq!(stopped["calls"],first.calls);
    operator::clear_stop(&run).unwrap();
    let resumed=collect(&f.staging,&f.canonical,&url,&spec).await.unwrap();
    assert!(resumed.calls>=first.calls);
    assert_eq!(snapshot(&f.canonical),before);
    server.abort();
}

/// The production engine against a loopback LS coordinator, never broker egress.
#[tokio::test]
async fn degate_reimport_us_without_calendar_stop_resume_apply_preserves_values() {
    for period in ["D","1m"] {
        let f=Fixture::new();
        let _owner=crate::series_ledger_store::test_owner(&f.canonical);
        std::fs::remove_file(f.canonical.join("shared/market-calendar/market-ledger.json")).unwrap();
        let root=f.canonical.to_str().unwrap();
        for name in ["_update.json","_progress.json"] { std::fs::remove_file(f.canonical.join("candle-store").join(name)).unwrap(); }
        crate::collection_targets::test_admit(&f.canonical,&["005930"],&["AAPL"]);
        assert!(!f.canonical.join("shared/market-calendar/market-ledger.json").exists());
        crate::provider_bad_rows::tests::initialize(root);
        let catalog=f.canonical.join("shared/catalog/us/symbols.json");
        std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
        std::fs::write(&catalog,r#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#).unwrap();
        let mut spec=spec(period,"20261027","20261030");
        spec.coordinates[0].venue="us".into();spec.coordinates[0].code="AAPL".into();
        spec.badrow_policy=Some(crate::provider_bad_rows::policy::current(root).unwrap());
        let old=if period=="D" {vec![row("20261028"),row("20261030")]} else {
            let mut r=row("20261030");r.candle.ts=crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20261030","093000");vec![r]
        };
        f.original(&spec.coordinates[0],&old);
        require_daily(&spec.coordinates).unwrap();require_targets(&f.canonical,&spec.coordinates).unwrap();
        let original=std::fs::read(f.canonical.join(spec.coordinates[0].path())).unwrap();
        let calls=Arc::new(AtomicUsize::new(0));let seen=calls.clone();
        let manifest=f.staging.join("fixed-run/manifest.json");let run=f.staging.join("fixed-run");
        let app=axum::Router::new().route("/v2/execute",axum::routing::post(move |axum::Json(input):axum::Json<Value>| {
            let (seen,manifest,run)=(seen.clone(),manifest.clone(),run.clone());
            async move {
                let n=seen.fetch_add(1,Ordering::SeqCst)+1;
                let m:Manifest=serde_json::from_slice(&std::fs::read(manifest).unwrap()).unwrap();
                assert_eq!(m.calls,n as u64,"reservation precedes LS delivery");
                assert_eq!(input["max_physical_attempts"],1);
                let tr=if period=="1m" {"g3203"} else {"g3204"};
                assert_eq!(input["tr"],tr);
                let body=&input["body"][format!("{tr}InBlock")];
                assert_eq!(body["symbol"],"AAPL");assert_eq!(body["exchcd"],"82");
                let row=|date:&str, high:f64|json!({"date":date,"loctime":"093100","open":100.,"high":high,"low":90.,"close":105.,"volume":10.,"exevol":10.});
                if period=="D" && n==3 {
                    return axum::Json(json!({"status":200,"headers":{"tr_cont":"N"},"payload":{"rsp_cd":"IGW40011"},
                        "sent_at":"2026-11-02T12:00:00Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}));
                }
                let (rows,next,header)=if period=="D" && n==1 {
                    operator::request_stop(&run).unwrap();
                    (vec![row("20261030",110.),row("20261029",80.)],"20261029","Y")
                } else if period=="D" {
                    assert_eq!(body["cts_date"],"20261029");
                    (vec![row("20261028",110.)],"20261028","Y")
                } else {(vec![row("20261030",110.)],"00000000","N")};
                axum::Json(json!({"status":200,"headers":{"tr_cont":header,"tr_cont_key":"fixture-next"},
                    "payload":{"rsp_cd":"00000",format!("{tr}OutBlock"):{"cts_date":next,"cts_info":"0","cts_time":"093100"},format!("{tr}OutBlock1"):rows},
                    "sent_at":"2026-11-02T12:00:00Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}))
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let address=listener.local_addr().unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let ls=crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}"));
        if period=="D" {
            let error=collect_sources(&f.staging,&f.canonical,"http://127.0.0.1:1",&spec,Some(&ls)).await.unwrap_err();
            assert_eq!(error.to_string(),"operator_stop_requested");
            let saved:Manifest=serde_json::from_slice(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap()).unwrap();
            assert_eq!(saved.calls,1);assert_eq!(saved.candidates[0].pages.len(),1);
            assert_eq!(std::fs::read(f.canonical.join(spec.coordinates[0].path())).unwrap(),original);
            operator::clear_stop(&f.staging.join("fixed-run")).unwrap();
        }
        let m=collect_sources(&f.staging,&f.canonical,"http://127.0.0.1:1",&spec,Some(&ls)).await.unwrap();
        let c=&m.candidates[0];assert!(c.comparison.eligible,"{:?} {:?}",c.comparison.reasons,c.failure_detail);
        assert_eq!(c.provider_bad_rows.len(),if period=="D" {1}else{0});
        assert_eq!(calls.load(Ordering::SeqCst),if period=="D" {3}else{1});
        let rows=parse_csv(&read_fixed(&f.staging.join("fixed-run"),c.candidate_ref.as_ref().unwrap(),c.candidate_sha256.as_ref().unwrap()).unwrap()).unwrap();
        assert_eq!(rows.len(),old.len());assert!(rows.iter().all(|r|r.source=="ls" && r.price_basis==spec.coordinates[0].basis()));
        assert!(rows.iter().all(|r| (r.candle.open,r.candle.high,r.candle.low,r.candle.close,r.candle.volume)==(100.,110.,90.,105.,10.)));
        if period=="1m" {assert_eq!(rows[0].candle.ts,old[0].candle.ts,"LS end-label becomes interval start exactly once");}
        let hash=sha(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap());
        let result=operator::apply(&f.staging,&f.canonical,&spec.run_id,&hash).await.unwrap();
        assert_eq!(result["results"][0]["status"],"applied");
        let receipt:ApplyReceipt=serde_json::from_slice(&std::fs::read(f.staging.join("fixed-run/applications/0/receipt.json")).unwrap()).unwrap();
        assert_eq!(receipt.backup_sha256.as_deref(),Some(sha(&original).as_str()));
        assert_eq!(std::fs::read(f.staging.join("fixed-run/applications/0/canonical.csv")).unwrap(),original);
        assert_eq!(operator::reconcile(&f.canonical,&f.staging.join("fixed-run"),&m,0,&hash).unwrap(),"applied");
        if period=="D" {let gaps=crate::provider_bad_rows::ingestion::gaps(root,"us","us","AAPL",period,None).unwrap();assert_eq!(gaps.unhandled,1);}
        println!("US {period}: calls={} backup={} WAL={:?}; stop/resume and reconciliation verified",m.calls,receipt.backup_sha256.as_deref().unwrap(),receipt.wal_tx);
        server.abort();
    }
}

#[test]
fn bt156_coordinate_path_additively_resolves_by_id_one_minute_locator() {
    let key = crate::us_ticker_identity::UsSecurityKey::issue(
        "AAPL", "NAS", Some("0000320193"), None, None, 1,
    )
    .unwrap();
    let by_id = format!("candle-store/us/by-id/1m/{}.csv", key.as_str());
    let coordinate = Coordinate {
        venue: "us".into(),
        period: "1m".into(),
        code: "AAPL".into(),
        start: "20261030".into(),
        target: "20261030".into(),
        path: Some(by_id.clone()),
    };
    assert!(coordinate.supported());
    assert_eq!(coordinate.path(), by_id);
    let legacy = Coordinate { path: None, ..coordinate };
    assert_eq!(legacy.path(), "candle-store/us/1m/AAPL.csv");
}

async fn bt169_ls_mock(
    payload: Value,
) -> (
    crate::ls_rest::LsAuth,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let app = axum::Router::new().route(
        "/v2/execute",
        axum::routing::post(move |axum::Json(input): axum::Json<Value>| {
            let seen = seen.clone();
            let payload = payload.clone();
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                assert_eq!(input["tr"], "g3204");
                assert_eq!(input["max_physical_attempts"], 1);
                axum::Json(json!({
                    "status": 200,
                    "headers": {"tr_cont": "N", "tr_cont_key": "bt169-next"},
                    "payload": payload,
                    "sent_at": "2026-11-02T12:00:00Z",
                    "attempts": 1,
                    "result": "success",
                    "outcome_unknown": false,
                    "error": null
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (
        crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}")),
        calls,
        server,
    )
}

#[tokio::test]
async fn bt169_us_by_id_reimport_with_ls_bad_row_classifies_applies_and_settles() {
    use crate::provider_bad_rows::ingestion;
    use crate::us_ticker_identity::identity_map::IdentityRecord;
    use crate::us_ticker_identity::{IdentityMapStore, UsSecurityKey};
    use crate::us_ticker_identity::coords::{initialize_by_id_layout, UsStoreLayout};
    let f = Fixture::new();
    let _owner = crate::series_ledger_store::test_owner(&f.canonical);
    let root = f.canonical.to_str().unwrap();
    crate::collection_targets::test_admit(&f.canonical, &["005930"], &["AAPL"]);
    initialize_by_id_layout(root, "bt169-generation").unwrap();
    assert!(matches!(
        crate::us_ticker_identity::coords::detect_layout(root).unwrap(),
        UsStoreLayout::ByIdV1 { .. }
    ));
    crate::provider_bad_rows::tests::initialize(root);
    let catalog = f.canonical.join("shared/catalog/us/symbols.json");
    std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
    std::fs::write(
        &catalog,
        r#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
    )
    .unwrap();
    let key = UsSecurityKey::issue("AAPL", "NAS", Some("0000320193"), None, None, 1).unwrap();
    let other_key =
        UsSecurityKey::issue("AAPL", "NAS", Some("0000320193"), None, None, 2).unwrap();
    assert_ne!(key.as_str(), other_key.as_str());
    let by_id = format!("candle-store/us/by-id/D/{}.csv", key.as_str());
    let mut spec = spec("D", "20261028", "20261030");
    spec.coordinates[0] = Coordinate {
        venue: "us".into(),
        period: "D".into(),
        code: "AAPL".into(),
        start: "20261028".into(),
        target: "20261030".into(),
        path: Some(by_id),
    };
    assert_eq!(spec.coordinates[0].security_key().as_deref(), Some(key.as_str()));
    IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(root))
        .register(
            IdentityRecord::new("AAPL", "NAS", Some("0000320193"), None, None, 1).unwrap(),
        )
        .unwrap();
    spec.badrow_policy = Some(crate::provider_bad_rows::policy::current(root).unwrap());
    let ls_row = |date: &str, open: f64, high: f64, low: f64, close: f64, volume: f64| {
        json!({
            "date": date, "loctime": "093100",
            "open": open, "high": high, "low": low, "close": close,
            "volume": volume, "exevol": volume
        })
    };
    let payload = json!({
        "rsp_cd": "00000",
        "g3204OutBlock": {"cts_date": "20261028", "cts_info": "0", "cts_time": "093000"},
        "g3204OutBlock1": [
            ls_row("20261030", 100., 110., 90., 105., 10.),
            ls_row("20261029", 0., 0., 0., 0., 0.),
            ls_row("20261028", 100., 110., 90., 105., 10.),
            ls_row("20261027", 0., 0., 0., 0., 0.)
        ]
    });
    let payload_text = payload.to_string();
    let response_hash = sha(payload_text.as_bytes());
    // Seed an existing bad-row item for the same ticker but another life that
    // shares this raw response hash. An unkeyed filter would mix it in.
    let ts27 = NaiveDate::parse_from_str("20261027", "%Y%m%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let mut proof = crate::candle_ingestion::ProviderProof {
        provider: "ls".into(),
        endpoint_tr: "g3204".into(),
        response_hash,
        raw_response: payload_text,
        response_at: "2026-11-02T12:00:00Z".into(),
        http_status: 200,
        ..Default::default()
    };
    let other_page = ingestion::classify_with_key(
        root,
        "bt169-other-life",
        &ingestion::Coordinate {
            market: "us",
            venue: "us",
            session: "regular",
            symbol: "AAPL",
            period: "D",
        },
        Some(other_key.as_str()),
        &mut proof,
        Some((ts27, ts27)),
        |ts| Ok(Some(ts)),
        chrono::Utc::now(),
        false,
    )
    .unwrap();
    let other_id = other_page
        .labels
        .iter()
        .find_map(|label| label.bad_item_id.clone())
        .expect("other-life bad row recorded");
    let seeded = crate::provider_bad_rows::load(root).unwrap();
    assert_eq!(
        seeded.items[&other_id].observation.security_key.as_deref(),
        Some(other_key.as_str())
    );
    f.original(
        &spec.coordinates[0],
        &[row("20261028"), row("20261030")],
    );
    let (ls, calls, server) = bt169_ls_mock(payload).await;
    let manifest = collect_sources(&f.staging, &f.canonical, "http://127.0.0.1:1", &spec, Some(&ls))
        .await
        .unwrap();
    let c = &manifest.candidates[0];
    assert!(c.failure_detail.is_none(), "{:?}", c.failure_detail);
    assert!(c.comparison.eligible, "{:?}", c.comparison.reasons);
    assert_eq!(c.provider_bad_rows.len(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let doc = crate::provider_bad_rows::load(root).unwrap();
    let bad_id = &c.provider_bad_rows[0];
    assert_eq!(
        doc.items[bad_id].observation.security_key.as_deref(),
        Some(key.as_str())
    );
    assert!(doc.items.contains_key(&other_id));
    assert_ne!(bad_id, &other_id);
    assert!(!c.provider_bad_rows.contains(&other_id));
    assert_eq!(
        doc.items[bad_id].observation.response_sha256,
        doc.items[&other_id].observation.response_sha256,
        "other life shares the raw response hash so the key filter is what excludes it"
    );
    let buckets = provider_gap_buckets(&f.canonical, c).unwrap();
    let expected = crate::provider_bad_rows::bucket(&doc.items[bad_id].observation)
        .unwrap()
        .unwrap();
    let other_bucket = crate::provider_bad_rows::bucket(&doc.items[&other_id].observation)
        .unwrap()
        .unwrap();
    assert_eq!(buckets, std::collections::BTreeSet::from([expected]));
    assert!(!buckets.contains(&other_bucket));
    let receipt = apply_coordinate(&f.staging, &f.canonical, &spec, 0)
        .await
        .unwrap();
    assert_eq!(receipt.projection, "applied", "{:?}", receipt.error);
    assert!(receipt.error.is_none());
    assert!(!receipt.error.as_deref().unwrap_or("").contains("us_identity_migration_required"));
    server.abort();
}

#[tokio::test]
async fn bt169_us_by_id_reimport_unkeyed_coordinate_still_fails_closed() {
    use crate::us_ticker_identity::coords::{initialize_by_id_layout, UsStoreLayout};
    let f = Fixture::new();
    let _owner = crate::series_ledger_store::test_owner(&f.canonical);
    let root = f.canonical.to_str().unwrap();
    crate::collection_targets::test_admit(&f.canonical, &["005930"], &["AAPL"]);
    initialize_by_id_layout(root, "bt169-generation").unwrap();
    assert!(matches!(
        crate::us_ticker_identity::coords::detect_layout(root).unwrap(),
        UsStoreLayout::ByIdV1 { .. }
    ));
    crate::provider_bad_rows::tests::initialize(root);
    let catalog = f.canonical.join("shared/catalog/us/symbols.json");
    std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
    std::fs::write(
        &catalog,
        r#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
    )
    .unwrap();
    let mut spec = spec("D", "20261028", "20261030");
    spec.coordinates[0] = Coordinate {
        venue: "us".into(),
        period: "D".into(),
        code: "AAPL".into(),
        start: "20261028".into(),
        target: "20261030".into(),
        path: None,
    };
    assert_eq!(spec.coordinates[0].security_key(), None);
    spec.badrow_policy = Some(crate::provider_bad_rows::policy::current(root).unwrap());
    f.original(
        &spec.coordinates[0],
        &[row("20261028"), row("20261030")],
    );
    let payload = json!({
        "rsp_cd": "00000",
        "g3204OutBlock": {"cts_date": "20261028", "cts_info": "0", "cts_time": "093000"},
        "g3204OutBlock1": [
            {"date":"20261030","loctime":"093100","open":100.,"high":110.,"low":90.,"close":105.,"volume":10.,"exevol":10.},
            {"date":"20261029","loctime":"093100","open":0.,"high":0.,"low":0.,"close":0.,"volume":0.,"exevol":0.},
            {"date":"20261028","loctime":"093100","open":100.,"high":110.,"low":90.,"close":105.,"volume":10.,"exevol":10.}
        ]
    });
    let (ls, calls, server) = bt169_ls_mock(payload).await;
    let manifest = collect_sources(&f.staging, &f.canonical, "http://127.0.0.1:1", &spec, Some(&ls))
        .await
        .unwrap();
    let c = &manifest.candidates[0];
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!c.comparison.eligible);
    assert_eq!(c.comparison.reasons, ["candidate_integrity_or_proof_failed"]);
    let detail = c.failure_detail.as_deref().unwrap();
    assert!(
        detail.contains("us_identity_migration_required"),
        "{detail}"
    );
    assert_eq!(apply_coordinate(&f.staging, &f.canonical, &spec, 0).await.unwrap().projection, "ineligible");
    server.abort();
}

#[tokio::test]
async fn bt170_us_cik_by_id_applied_pending_settlement_recovers_to_settled() {
    use crate::us_ticker_identity::coords::initialize_by_id_layout;
    use crate::us_ticker_identity::identity_map::IdentityRecord;
    use crate::us_ticker_identity::{IdentityMapStore, UsSecurityKey};
    let f = Fixture::new();
    let _owner = crate::series_ledger_store::test_owner(&f.canonical);
    let root = f.canonical.to_str().unwrap();
    crate::collection_targets::test_admit(&f.canonical, &["005930"], &["EWY"]);
    initialize_by_id_layout(root, "bt170-generation").unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    let catalog = f.canonical.join("shared/catalog/us/symbols.json");
    std::fs::create_dir_all(catalog.parent().unwrap()).unwrap();
    std::fs::write(
        &catalog,
        r#"[{"symbol":"EWY","exchcd":"82","exchange":"NAS","source":["master"],"active":true}]"#,
    )
    .unwrap();
    let key = UsSecurityKey::issue(
        "EWY",
        "NAS",
        Some("0000930667"),
        Some("S000004258"),
        Some("C000011962"),
        1,
    )
    .unwrap();
    assert_eq!(key.as_str(), "cik-0000930667__s-S000004258__c-C000011962");
    assert_eq!(key.symbol(), None);
    IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(root))
        .register(
            IdentityRecord::new(
                "EWY",
                "NAS",
                Some("0000930667"),
                Some("S000004258"),
                Some("C000011962"),
                1,
            )
            .unwrap(),
        )
        .unwrap();
    let by_id = format!("candle-store/us/by-id/D/{}.csv", key.as_str());
    let mut spec = spec("D", "20261028", "20261030");
    spec.coordinates[0] = Coordinate {
        venue: "us".into(),
        period: "D".into(),
        code: "EWY".into(),
        start: "20261028".into(),
        target: "20261030".into(),
        path: Some(by_id),
    };
    spec.badrow_policy = Some(crate::provider_bad_rows::policy::current(root).unwrap());
    let ls_row = |date: &str, open: f64, high: f64, low: f64, close: f64, volume: f64| {
        json!({
            "date": date, "loctime": "093100",
            "open": open, "high": high, "low": low, "close": close,
            "volume": volume, "exevol": volume
        })
    };
    let payload = json!({
        "rsp_cd": "00000",
        "g3204OutBlock": {"cts_date": "20261028", "cts_info": "0", "cts_time": "093000"},
        "g3204OutBlock1": [
            ls_row("20261030", 100., 110., 90., 105., 10.),
            ls_row("20261029", 0., 0., 0., 0., 0.),
            ls_row("20261028", 100., 110., 90., 105., 10.),
            ls_row("20261027", 0., 0., 0., 0., 0.)
        ]
    });
    f.original(&spec.coordinates[0], &[row("20261028"), row("20261030")]);
    let (ls, _calls, server) = bt169_ls_mock(payload).await;
    let manifest = collect_sources(&f.staging, &f.canonical, "http://127.0.0.1:1", &spec, Some(&ls))
        .await
        .unwrap();
    let c = &manifest.candidates[0];
    assert!(c.comparison.eligible, "{:?} {:?}", c.comparison.reasons, c.failure_detail);
    let receipt = apply_coordinate(&f.staging, &f.canonical, &spec, 0)
        .await
        .unwrap();
    assert_eq!(receipt.projection, "applied", "{:?}", receipt.error);
    server.abort();

    let run = f.staging.join(&spec.run_id);
    let hash = sha(&std::fs::read(run.join("manifest.json")).unwrap());
    let captured = operator::capture(root, &spec.coordinates[0], &hash).unwrap();
    std::fs::write(run.join("settlement-0.json"), serde_json::to_vec(&captured).unwrap()).unwrap();
    std::fs::write(
        run.join("recovery-result.json"),
        json!([{
            "settlement_file": "settlement-0.json",
            "status": "binding_alarm",
            "reason": "US reset by-id symbol unavailable"
        }])
        .to_string(),
    )
    .unwrap();
    let isolated_id = format!("us:regular:EWY:{}:D:2026-10-30", key.as_str());
    let update = json!({
        "campaign_id": "bt170",
        "target_date": "2026-10-30",
        "isolated": {
            (isolated_id.clone()): {
                "leg": {
                    "symbol": {
                        "symbol": "EWY", "exchcd": "82", "exchange": "NAS",
                        "active": true, "source": ["master"],
                        "security_key": key.as_str()
                    },
                    "period": "D",
                    "security_key": key.as_str(),
                    "tier": "Cold",
                    "daily_back_days": 30,
                    "target_date": "2026-10-30",
                    "bucket_id": "2026-10-30"
                },
                "state": {
                    "asset": "equity", "market": "us", "venue": "regular",
                    "symbol": "EWY", "timeframe": "D", "bucket_id": "2026-10-30",
                    "basis_change": {"detected_at": "2026-10-30T01:00:00Z"},
                    "last_error_class": "basis_mismatch",
                    "last_error": "basis_mismatch: fixture",
                    "coverage_state": "missing_retryable",
                    "execution_state": "settled",
                    "was_isolated": true
                }
            }
        }
    });
    std::fs::write(
        f.canonical.join("candle-store/_us_update.json"),
        update.to_string(),
    )
    .unwrap();

    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    operator::recover(root).unwrap();

    let settlement: Value = serde_json::from_slice(
        &std::fs::read(sibling.join("fixed-run/settlement-0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settlement["result"], "settled", "{settlement}");
    let recovery: Value = serde_json::from_slice(
        &std::fs::read(sibling.join("fixed-run/recovery-result.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(recovery[0]["status"], "applied", "{recovery}");
    assert!(
        recovery
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["status"] != "binding_alarm"),
        "{recovery}"
    );
    let update: Value = serde_json::from_slice(
        &std::fs::read(f.canonical.join("candle-store/_us_update.json")).unwrap(),
    )
    .unwrap();
    assert!(
        update["isolated"].get(&isolated_id).is_none()
            || update["isolated"].as_object().is_some_and(|map| map.is_empty()),
        "EWY basis hold must be released: {update}"
    );
}

// ---- BT D571 ING-P1-5: superseded replacement binding ----

async fn d571_pending_replacement() -> (
    Fixture,
    Arc<crate::series_ledger_store::StoreHandle>,
    RunSpec,
    String,
    String,
    String,
) {
    let (f, owner, spec, _) = p5f3_fixture().await;
    let root = f.canonical.to_str().unwrap().to_string();
    let (id, _) = p5f3_basis(&f, &spec);
    let hash = sha(&std::fs::read(f.staging.join("fixed-run/manifest.json")).unwrap());
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = Some(root.clone()));
    assert!(
        operator::apply(&f.staging, &f.canonical, &spec.run_id, &hash)
            .await
            .is_err()
    );
    operator::SETTLEMENT_FAILURE.with(|slot| *slot.borrow_mut() = None);
    let receipt: Value = serde_json::from_slice(
        &std::fs::read(f.staging.join("fixed-run/applications/0/receipt.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["projection"], "applied", "{receipt}");
    let settlement: Value = serde_json::from_slice(
        &std::fs::read(f.staging.join("fixed-run/settlement-0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settlement["result"], "pending");
    (f, owner, spec, hash, root, id)
}

fn d571_apply_normal_followup(f: &Fixture, spec: &RunSpec, root: &str) -> String {
    let coordinate_path = spec.coordinates[0].path();
    let csv = f.canonical.join(&coordinate_path);
    let existing = crate::candle_csv::read(&csv).unwrap();
    let source = existing
        .first()
        .map(|r| r.source.clone())
        .unwrap_or_else(|| "kis".into());
    let basis = existing
        .first()
        .map(|r| r.price_basis.clone())
        .unwrap_or_else(|| "adjusted".into());
    let (provider, endpoint) = if source == "ls" {
        ("ls", "t8451")
    } else {
        ("kis", "FHKST03010100")
    };
    let raw = json!({"output2": []}).to_string();
    let proof = crate::candle_ingestion::ProviderProof {
        provider: provider.into(),
        endpoint_tr: endpoint.into(),
        raw_response: raw.clone(),
        response_hash: sha(raw.as_bytes()),
        response_at: "2026-09-19T00:00:00Z".into(),
        http_status: 200,
        ..Default::default()
    };
    let rows = crate::candle_provenance::attribute_with(
        root,
        &coordinate_path,
        &[row("20260919").candle],
        "D",
        vec![proof],
    )
    .unwrap();
    assert_eq!(rows[0].source, source, "follow-up provider must match canonical");
    assert_eq!(rows[0].price_basis, basis);
    let permit = crate::series_ledger_store::runtime_write(root).unwrap();
    crate::candle_wal::merge_runtime(
        &permit,
        root,
        &csv,
        rows,
        "D",
        crate::candle_wal::MergeMode::Upsert,
    )
    .unwrap();
    sha(&std::fs::read(&csv).unwrap())
}

#[tokio::test]
async fn d571_superseded_replacement_settles_after_normal_followup_wal_commit() {
    let (f, _owner, spec, hash, root, id) = d571_pending_replacement().await;
    let before_progress = store_alias::current_update_progress(&root);
    let current = d571_apply_normal_followup(&f, &spec, &root);
    let run = f.staging.join("fixed-run");
    let m: Manifest =
        serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    assert_ne!(
        current,
        m.candidates[0].candidate_sha256.clone().unwrap(),
        "follow-up must advance the CSV hash past the replacement"
    );
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    operator::recover(&root).unwrap();

    let run = sibling.join("fixed-run");
    let receipt: Value = serde_json::from_slice(
        &std::fs::read(run.join("applications/0/receipt.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["projection"], "superseded", "{receipt}");
    assert!(receipt["error"].is_null(), "{receipt}");
    let settlement: Value = serde_json::from_slice(
        &std::fs::read(run.join("settlement-0.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settlement["result"], "superseded", "{settlement}");

    let status = operator::status(&sibling, "fixed-run").unwrap();
    assert_eq!(status["applied_count"], json!(1), "{status}");
    assert_eq!(status["unsettled_count"], json!(0), "{status}");
    assert_eq!(status["failed_count"], json!(0), "{status}");
    assert_eq!(
        store_alias::current_update_progress(&root)
            .coordinates
            .get(&id)
            .map(|state| state.last_error.clone()),
        before_progress.coordinates.get(&id).map(|state| state.last_error.clone()),
        "superseded settlement must not clobber coordinate progress"
    );

    let receipt_bytes = std::fs::read(run.join("applications/0/receipt.json")).unwrap();
    let settlement_bytes = std::fs::read(run.join("settlement-0.json")).unwrap();
    operator::recover(&root).unwrap();
    assert_eq!(
        std::fs::read(run.join("applications/0/receipt.json")).unwrap(),
        receipt_bytes,
        "second recovery must be an idempotent no-op"
    );
    assert_eq!(
        std::fs::read(run.join("settlement-0.json")).unwrap(),
        settlement_bytes
    );
    let _ = hash;
}

#[tokio::test]
async fn d571_direct_disk_tamper_without_wal_commit_stays_binding_alarm() {
    let (f, _owner, spec, hash, _root, _id) = d571_pending_replacement().await;
    let run = f.staging.join("fixed-run");
    let m: Manifest =
        serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    let csv = f.canonical.join(spec.coordinates[0].path());
    let mut bytes = std::fs::read(&csv).unwrap();
    bytes.extend_from_slice(b"\n");
    std::fs::write(&csv, &bytes).unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "binding_alarm"
    );
}

#[tokio::test]
async fn d571_replacement_with_different_new_sha_stays_binding_alarm() {
    let (f, _owner, spec, hash, _root, _id) = d571_pending_replacement().await;
    let run = f.staging.join("fixed-run");
    let mut m: Manifest =
        serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    let different = "b".repeat(64);
    m.candidates[0].candidate_sha256 = Some(different.clone());
    let receipt_path = run.join("applications/0/receipt.json");
    let mut receipt: Value = serde_json::from_slice(&std::fs::read(&receipt_path).unwrap()).unwrap();
    receipt["candidate_sha256"] = json!(different);
    std::fs::write(&receipt_path, serde_json::to_vec(&receipt).unwrap()).unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "binding_alarm"
    );
    let _ = spec;
}

#[tokio::test]
async fn d571_modified_backup_csv_stays_binding_alarm() {
    let (f, _owner, spec, hash, root, _id) = d571_pending_replacement().await;
    let _current = d571_apply_normal_followup(&f, &spec, &root);
    let run = f.staging.join("fixed-run");
    let m: Manifest =
        serde_json::from_slice(&std::fs::read(run.join("manifest.json")).unwrap()).unwrap();
    let backup = run.join("applications/0/canonical.csv");
    let mut bytes = std::fs::read(&backup).unwrap();
    bytes.extend_from_slice(b"\n");
    std::fs::write(&backup, &bytes).unwrap();
    assert_eq!(
        operator::reconcile(&f.canonical, &run, &m, 0, &hash).unwrap(),
        "binding_alarm"
    );
}

#[tokio::test]
async fn d571_status_envelope_uses_cached_snapshot_and_manifest_header() {
    let (f, _owner, _spec, _) = p5f3_fixture().await;
    let sibling = f.root.join("canonical-kis-reimport");
    std::fs::rename(&f.staging, &sibling).unwrap();
    let root = f.canonical.to_str().unwrap();
    crate::provider_bad_rows::tests::initialize(root);
    let before_cache = operator::manifest_header_cache_len();
    let first = operator::status_envelope(root).unwrap();
    assert_eq!(first["current_approval_source"], "operational");
    assert_eq!(first["current_approval_entry_count"], 18);
    assert_eq!(first["runs"][0]["run_id"], "fixed-run");
    assert_eq!(first["runs"][0]["coordinate_count"], 1);
    assert!(operator::manifest_header_cache_len() > before_cache);
    let cached_len = operator::manifest_header_cache_len();
    let second = operator::status_envelope(root).unwrap();
    assert_eq!(second, first);
    assert_eq!(operator::manifest_header_cache_len(), cached_len);
}
