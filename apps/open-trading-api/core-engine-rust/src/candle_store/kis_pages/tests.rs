use super::*;
use serde_json::json;

#[test]
fn unit2_prepare_pending_classifies_before_numeric_page_failure() {
    for all_bad in [false,true] {
        let root_dir = crate::test_temp::TestTempDir::new("unit2-prepare");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();let root_str=root.to_str().unwrap();
        crate::provider_bad_rows::tests::initialize(root_str);
        let task=UpdateTask{venue:"krx".into(),code:"005930".into(),period:"D".into(),key:"fixture".into(),catch_up:None};
        let cursor=Cursor::new("D","20030102","20030104").unwrap();
        let rows=(2..=4).map(|day|json!({"stck_bsop_date":format!("2003010{day}"),"stck_oprc":if all_bad || day==2 {"malformed"} else {"100"},"stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"})).collect::<Vec<_>>();
        let raw=json!({"rt_cd":"0","output2":rows}).to_string();
        let pending=prepare_page_inner(root_str,&task,&cursor,200,&json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes())}),Some(root_str)).unwrap();
        assert!(pending.page.cursor_after.finished());
        let mut proof=pending.provider.clone();
        let replay=classify_stock_page(root_str,"kis-page",&task,&cursor,&mut proof,true,None).unwrap();
        assert_eq!(replay.rows.len(),if all_bad {0} else {2});assert_eq!(replay.oldest(),Some(cursor.start));
        assert_eq!(std::fs::read_to_string(root.join(&proof.raw_response_ref)).unwrap(),raw);
        let unknown=json!({"rt_cd":"0","output2":[{"stck_bsop_date":"unknown","stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"}]}).to_string();
        assert!(prepare_page_inner(root_str,&task,&cursor,200,&json!({"raw_response":unknown,"response_sha256":crate::candle_csv::sha(unknown.as_bytes())}),Some(root_str)).is_err());
        let doc=crate::provider_bad_rows::load(root_str).unwrap();let item=doc.items.values().find(|i|i.observation.date.is_none()).unwrap();
        assert_eq!(item.observation.problem_fields,vec!["stck_bsop_date"]);
        assert!(item.observation.timestamp.is_none());
        let _=std::fs::remove_dir_all(root);
    }
}

#[test]
fn u10_short_daily_suffix_preserves_prefix_and_serialized_cursor() {
    // Synthetic mechanism test using the observed page boundaries, not prices
    // copied from the live response. A short response can expose another suffix.
    let mut journal = Journal::new("D", "19850104", "19850221").unwrap();
    for (rows, oldest, next_end) in [
        (9, "19850209", "19850208"),
        (5, "19850204", "19850203"),
    ] {
        let ts = Cursor::new("D", oldest, oldest).unwrap().start;
        journal.cursor.advance("D", rows, Some(ts), None);
        journal.calls += 1;
        journal = serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
        assert!(!journal.cursor.finished());
        assert_eq!(journal.cursor.date(journal.cursor.inner_end), next_end);
        assert_eq!(journal.cursor.date(journal.cursor.window_start), "19850104");
    }
    assert_eq!(journal.calls, 2);
    let mut capped = journal.cursor.clone();
    capped.cap();
    assert_eq!(capped.termination, Some(Termination::RangeUnverified));
    // Reaching the original floor completes the range; an empty prefix may
    // complete traversal too, while reimport's missing-date comparison remains.
    let mut empty = journal.cursor.clone();
    empty.advance("D", 0, None, None);
    assert!(empty.finished());
    let floor = journal.cursor.start;
    journal.cursor.advance("D", 3, Some(floor), None);
    assert!(journal.cursor.finished());
    for oldest in [None, Some(floor + 90 * 86400)] {
        let mut stalled = Cursor::new("D", "19850104", "19850221").unwrap();
        stalled.advance("D", 5, oldest, None);
        assert_eq!(stalled.termination, Some(Termination::NoProgress));
    }
}

fn minute_row(time: &str) -> Value {
    serde_json::json!({"stck_bsop_date":"20260930", "stck_cntg_hour":time,
        "stck_oprc":"100", "stck_hgpr":"110", "stck_lwpr":"90",
        "stck_prpr":"105", "cntg_vol":"10"})
}

#[test]
fn p5f4_minute_end_labels_closing_print_and_ls_unchanged() {
    let cursor = Cursor::new("1m", "20260930", "20260930").unwrap();
    let payload = serde_json::json!({"output2":[minute_row("090000"), minute_row("153000")]});
    let mut rows = parse_rows(&payload, &cursor).unwrap();
    let original = rows.clone();
    normalize_minute_storage(&mut rows, "krx").unwrap();
    assert_eq!(rows[0].ts, original[0].ts + 60);
    assert_eq!(rows[1], original[1]);
    let ls = crate::ls_rest::parse_t8452_candles(&serde_json::json!({"t8452OutBlock1":[{
        "date":"20260930", "time":"090100", "open":100, "high":110,
        "low":90, "close":105, "jdiff_vol":10
    }]}));
    assert_eq!(ls, vec![rows[0]]);
    assert_eq!(ls[0].ts, cursor.start + 541 * 60);
}

#[test]
fn p5f4_minute_full_page_raw_cursor_proof_and_storage_boundary() {
    let root_dir = crate::test_temp::TestTempDir::new("p5f4-pages");
    let root = root_dir.to_path_buf();
    let task = UpdateTask { venue: "krx".into(), code: "005930".into(),
        period: "1m".into(), key: String::new(), catch_up: None };
    let mut cursor = Cursor::new("1m", "20260930", "20260930").unwrap();
    cursor.inner_end = cursor.start + 720 * 60; // raw 12:00
    let mut seen = BTreeSet::new();
    for (oldest, newest) in [(601, 720), (540, 600)] {
        let rows: Vec<_> = (oldest..=newest).rev()
            .map(|m| minute_row(&format!("{:02}{:02}00", m / 60, m % 60))).collect();
        let raw = serde_json::json!({"rt_cd":"0", "output2":rows}).to_string();
        let envelope = serde_json::json!({"raw_response":raw,
            "response_sha256":crate::candle_csv::sha(raw.as_bytes())});
        let pending = prepare_page(root.to_str().unwrap(), &task, &cursor, 200, &envelope).unwrap();
        let saved = std::fs::read_to_string(root.join(&pending.provider.raw_response_ref)).unwrap();
        assert_eq!(saved, raw); // proof retains original times byte-for-byte
        let pending: Pending = serde_json::from_str(&serde_json::to_string(&pending).unwrap()).unwrap();
        let mut stored = parse_rows(&serde_json::from_str(&saved).unwrap(), &pending.page.cursor_before).unwrap();
        normalize_minute_storage(&mut stored, "krx").unwrap();
        assert_eq!(stored.last().unwrap().ts, cursor.inner_end + 60);
        assert_eq!(stored.len(), (newest - oldest + 1) as usize);
        seen.extend(stored.iter().map(|r| r.ts));
        cursor = pending.page.cursor_after;
        if oldest == 601 {
            assert_eq!(cursor.inner_end, cursor.start + 600 * 60);
            assert_eq!(cursor.query("krx", "1m").last().unwrap().1, "100000");
        }
    }
    assert!(cursor.finished());
    assert_eq!(seen, (541..=721).map(|m| cursor.start + m * 60).collect());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn p5f4_minute_normalization_conflicts_error_and_unproved_boundary_holds() {
    let cursor = Cursor::new("1m", "20260930", "20260930").unwrap();
    let payload = serde_json::json!({"output2":[minute_row("151900"), minute_row("152000")]});
    let mut rows = parse_rows(&payload, &cursor).unwrap();
    let held = normalize_minute_storage(&mut rows, "krx").unwrap();
    assert_eq!(held, vec![cursor.start + 920 * 60]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ts, cursor.start + 920 * 60); // verified 15:19 survives held raw 15:20
    let mut other = minute_row("090000");
    other["cntg_vol"] = "11".into();
    let payload = serde_json::json!({"output2":[minute_row("090000"), other]});
    assert!(parse_rows(&payload, &cursor).unwrap_err().to_string().contains("collision"));
    // The conflicting raw timestamps still fail, with their response proof retained.
    let root_dir = crate::test_temp::TestTempDir::new("p5f4-conflict");
    let root = root_dir.to_path_buf();
    let raw = serde_json::json!({"rt_cd":"0", "output2":payload["output2"]}).to_string();
    let hash = crate::candle_csv::sha(raw.as_bytes());
    let envelope = serde_json::json!({"raw_response":raw, "response_sha256":hash});
    let task = UpdateTask { venue: "krx".into(), code: "005930".into(),
        period: "1m".into(), key: String::new(), catch_up: None };
    let error = prepare_page(root.to_str().unwrap(), &task, &cursor, 200, &envelope).err().unwrap();
    assert!(error.to_string().contains("collision"));
    assert_eq!(std::fs::read_to_string(root.join(format!("candle-ingestion/provider-raw/{hash}.json"))).unwrap(), raw);
    let proofs: Vec<_> = std::fs::read_dir(root.join("candle-ingestion/provider-proofs")).unwrap().collect();
    assert_eq!(proofs.len(), 1);
    let proof: ProviderProof = serde_json::from_slice(&std::fs::read(proofs[0].as_ref().unwrap().path()).unwrap()).unwrap();
    assert_eq!(proof.response_hash, hash);
    assert_eq!(proof.cursor_before, proof.cursor_after);
    assert!(proof.end_proof.is_none());
    std::fs::remove_dir_all(root).unwrap();
    let payload = serde_json::json!({"output2":[minute_row("160000")]});
    let mut rows = parse_rows(&payload, &cursor).unwrap();
    assert_eq!(normalize_minute_storage(&mut rows, "krx").unwrap(), vec![cursor.start + 960 * 60]);
    assert!(rows.is_empty());
    let mut nx = parse_rows(&serde_json::json!({"output2":[minute_row("090000")]}), &cursor).unwrap();
    assert_eq!(normalize_minute_storage(&mut nx, "nxt").unwrap(), vec![cursor.start + 540 * 60]);
    assert!(nx.is_empty());
}

#[tokio::test]
async fn d571_ing_p1_3_nxt_1m_parks_before_any_kis_call_and_keeps_krx_1m_and_nxt_daily() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    assert!(!is_parked_minute_venue("krx", "1m"));
    assert!(!is_parked_minute_venue("nxt", "D"));
    assert!(!is_parked_minute_venue("nxt", "W"));
    assert!(!is_parked_minute_venue("nxt", "M"));
    assert!(!is_parked_minute_venue("nxt", "Y"));
    assert!(is_parked_minute_venue("nxt", "1m"));
    assert!(is_parked_minute_venue("NX", "1m"));

    let root_dir = crate::test_temp::TestTempDir::new("d571-p1-3-park");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    crate::provider_bad_rows::tests::initialize(&root);
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone();
                async move {
                    seen.fetch_add(1, Ordering::SeqCst);
                    let parse = |key: &str| {
                        NaiveDate::parse_from_str(query.get(key).map(String::as_str).unwrap_or(""), "%Y%m%d").ok()
                    };
                    let mut rows = Vec::new();
                    if let (Some(mut date), Some(end)) = (parse("from"), parse("to")) {
                        while date <= end {
                            rows.push(serde_json::json!({
                                "stck_bsop_date": date.format("%Y%m%d").to_string(),
                                "stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90",
                                "stck_clpr":"105","acml_vol":"10"
                            }));
                            date += chrono::Duration::days(1);
                        }
                    }
                    let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                    axum::Json(serde_json::json!({
                        "request": query,
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
        ),
        data_root: root.clone(),
        gateway_internal_url: url,
        backtest_jobs: crate::backtester::JobStore::new(),
    };
    let now = DateTime::parse_from_rfc3339("2026-12-22T06:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let task_1m = UpdateTask {
        venue: "nxt".into(),
        code: "005930".into(),
        period: "1m".into(),
        key: "nxt:005930:1m".into(),
        catch_up: None,
    };
    let mut progress = UpdateProgress {
        campaign_id: "d571-p1-3".into(),
        target_date: "2026-12-22".into(),
        ..Default::default()
    };
    let error = collect(&state, &task_1m, "2026-12-22", now, &mut progress, true)
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("label_unverified"), "{message}");
    assert!(message.contains("parked/unsupported"), "{message}");
    assert_eq!(hits.load(Ordering::SeqCst), 0, "no KIS HTTP request before parking");
    assert_eq!(execution_calls(&progress), 0);
    assert!(progress
        .coordinates
        .values()
        .all(|coordinate| coordinate.kis_physical_calls == 0));
    assert!(!csv_path(&root, "nxt", "1m", "005930").exists());
    let classified = crate::candle_store::classify_attempt_error(
        crate::candle_store::UpdateProvider::Kis,
        error,
    );
    assert_eq!(classified.error_class, "label_unverified");

    let request = crate::candle_ingestion::IngestionRequest {
        request_id: "d571-p1-3".into(),
        key: crate::candle_ingestion::IngestionKey {
            asset: "equity_kr".into(),
            market: "nxt".into(),
            symbol: "005930".into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        },
        source: "test".into(),
        request_source: "consumer_store_miss".into(),
        seed_depth_days: 0,
        required_start_ts: None,
        required_end_ts: None,
        resolver: None,
        state: crate::candle_ingestion::RequestState::Queued,
        attempt: 0,
        progress_percent: 0,
        checkpoint: crate::candle_ingestion::Checkpoint::default(),
        error: None,
        restarted_from: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let fetch_error = fetch_queue(&state, &request).await.err().expect("nxt:1m parked");
    assert!(
        fetch_error.cause.contains("label_unverified"),
        "{}",
        fetch_error.cause
    );
    assert!(
        fetch_error.cause.contains("parked/unsupported"),
        "{}",
        fetch_error.cause
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0, "fetch_queue parks before HTTP");

    let task_d = UpdateTask {
        venue: "nxt".into(),
        code: "005930".into(),
        period: "D".into(),
        key: "nxt:005930:D".into(),
        catch_up: None,
    };
    let mut daily_progress = UpdateProgress {
        campaign_id: "d571-p1-3-d".into(),
        target_date: "2026-12-21".into(),
        ..Default::default()
    };
    let id = coordinate_id(&daily_progress, &task_d);
    daily_progress
        .coordinates
        .insert(id, UpdateCoordinateState::default());
    let result = collect(
        &state,
        &task_d,
        "2026-12-21",
        now,
        &mut daily_progress,
        true,
    )
    .await;
    assert!(result.is_ok(), "nxt daily must still collect: {result:?}");
    assert_eq!(hits.load(Ordering::SeqCst), 1, "nxt:005930:D performed one KIS request");
    server.abort();
    let _ = server.await;
}

#[test]
fn p5f4_minute_stored_aggregation_keeps_right_boundary() {
    let cursor = Cursor::new("1m", "20260930", "20260930").unwrap();
    let start = cursor.start + 540 * 60;
    let bars: Vec<_> = (1..=6).map(|m| Candle::new(start + m * 60, 100., 110., 90., 105., 10.)).collect();
    let aggregated = aggregate_stored_minutes(&bars, 5);
    assert_eq!(aggregated.iter().map(|c| (c.ts, c.volume)).collect::<Vec<_>>(),
        vec![(start + 300, 50.), (start + 600, 10.)]);
}

#[test]
fn kh1_all_five_termination_meanings() {
    let mut c = Cursor::new("D", "20260101", "20260101").unwrap();
    c.advance("D", 0, None, None);
    assert_eq!(c.termination, Some(Termination::RangeComplete));
    let mut c = Cursor::new("D", "20250101", "20260101").unwrap();
    c.advance("D",
        0,
        None,
        Some((c.end + 86400, "measured fixture retention proof")),
    );
    assert_eq!(c.termination, Some(Termination::ProviderExhausted));
    let mut c = Cursor::new("D", "20250101", "20260101").unwrap();
    c.advance("D", 0, None, None);
    c.cap();
    assert_eq!(c.termination, Some(Termination::RangeUnverified));
    let mut c = Cursor::new("D", "20250101", "20260101").unwrap();
    c.cap();
    assert_eq!(c.termination, Some(Termination::CapReached));
    let mut c = Cursor::new("D", "20250101", "20260101").unwrap();
    c.advance("D", 100, Some(c.inner_end + c.unit), None);
    assert_eq!(c.termination, Some(Termination::NoProgress));
}

#[test]
fn kh1_full_window_inner_pages_and_restart_same_rows() {
    let mut c = Cursor::new("1m", "20260930", "20260930").unwrap();
    let input: Vec<_> = (0..621).map(|i| c.start + (540 + i) * 60).collect();
    let mut seen = std::collections::BTreeSet::new();
    let outer = c.window_start;
    while !c.finished() {
        let page: Vec<_> = input
            .iter()
            .rev()
            .filter(|&&t| t <= c.inner_end)
            .take(120)
            .copied()
            .collect();
        seen.extend(&page);
        c.advance("1m", page.len(), page.last().copied(), None);
        assert_eq!(c.window_start, outer);
        c = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    }
    assert_eq!(seen, input.into_iter().collect());
}

#[test]
fn kh1_short_and_empty_windows_do_not_hide_older_data() {
    let mut c = Cursor::new("D", "20250101", "20260101").unwrap();
    let mut windows = vec![];
    for count in [1, 0, 0, 1, 0] {
        if c.finished() {
            break;
        }
        windows.push((c.window_start, c.window_end));
        c.advance("D", count, Some(c.window_start), None);
    }
    assert!(c.finished());
    for pair in windows.windows(2) {
        assert_eq!(pair[1].1, pair[0].0 - 86400);
    }
    assert_eq!(windows.last().unwrap().0, c.start);
}

#[test]
fn kh1_holiday_previous_date_filtered_before_price_parse() {
    let c = Cursor::new("1m", "20261003", "20261003").unwrap();
    let p = serde_json::json!({"output2":[{"stck_bsop_date":"20261002"}]});
    assert!(parse_rows(&p, &c).unwrap().is_empty());
}

#[tokio::test]
async fn u28b_whole_bucket_pages_pending_resume_and_original_labels() {
    let root_dir = crate::test_temp::TestTempDir::new("u28b-pages");
    let root = root_dir.to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    // Partial caller ranges, crossing each existing outer window size. The
    // response limit is forced at the floor to exercise the whole-bucket probe.
    for (period, start) in [("W", "20240103"), ("M", "20200115"), ("Y", "19900601")] {
        let task = UpdateTask { venue: "krx".into(), code: "005930".into(),
            period: period.into(), key: String::new(), catch_up: None };
        let mut journal = Journal::new(period, start, "20260918").unwrap();
        let mut labels = Vec::new();
        let mut date = DateTime::from_timestamp(journal.cursor.start, 0).unwrap().date_naive();
        while date <= DateTime::from_timestamp(journal.cursor.end, 0).unwrap().date_naive() {
            // A non-start raw label is retained too (holiday Monday -> Tuesday).
            labels.push(date.succ_opt().unwrap().format("%Y%m%d").to_string());
            date = index_next_bucket(period, date);
        }
        let mut seen = BTreeSet::new();
        let mut requests = 0;
        let mut probed = false;
        while !journal.cursor.finished() {
            let cursor = &journal.cursor;
            cursor.check_period_bounds(period).unwrap();
            let q = cursor.query("krx", period);
            assert_eq!(q[2].1, cursor.date(Cursor::bucket_start(period, cursor.window_start)));
            assert_eq!(q[3].1, cursor.date(Cursor::bucket_end(period, cursor.inner_end)));
            let in_window: Vec<_> = labels.iter().filter(|d|
                **d >= cursor.date(cursor.window_start) && **d <= cursor.date(cursor.inner_end)).collect();
            let mut raw_rows: Vec<_> = in_window.iter().map(|d| serde_json::json!({
                "stck_bsop_date": d, "stck_oprc":"100", "stck_hgpr":"110",
                "stck_lwpr":"90", "stck_clpr":"105", "acml_vol":"10"
            })).collect();
            if requests == 0 {
                while raw_rows.len() < 100 { raw_rows.push(raw_rows[0].clone()); }
            }
            let raw = serde_json::json!({"rt_cd":"0", "output2":raw_rows}).to_string();
            let envelope = serde_json::json!({"raw_response":raw,
                "response_sha256":crate::candle_csv::sha(raw.as_bytes()), "request":q});
            journal.pending = Some(prepare_page(root.to_str().unwrap(), &task, cursor, 200, &envelope).unwrap());
            requests += 1;
            // Persist/reload at the same boundary as normal collect_pages. A
            // pending response is parsed without another provider request.
            journal = serde_json::from_str(&serde_json::to_string(&journal).unwrap()).unwrap();
            let pending = journal.pending.take().unwrap();
            let raw = std::fs::read_to_string(root.join(&pending.provider.raw_response_ref)).unwrap();
            let rows = parse_rows(&serde_json::from_str(&raw).unwrap(), &pending.page.cursor_before).unwrap();
            seen.extend(rows.iter().map(|c| pending.page.cursor_before.date(c.ts)));
            journal.cursor = pending.page.cursor_after;
            if requests == 1 {
                assert_eq!(journal.cursor.inner_end, Cursor::bucket_end(period, journal.cursor.window_start));
                probed = true;
            }
            assert!(requests < 10);
        }
        assert!(probed && requests > 2);
        assert_eq!(seen, labels.into_iter().collect());
        let mut old = journal.cursor.clone();
        old.inner_end -= 86400;
        assert!(old.check_period_bounds(period).unwrap_err().to_string().contains("from-scratch"));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn d573_w_cursor_42_year_walk_stays_within_25_pages_with_bucket_bounds() {
    let mut cursor = Cursor::new("W", "19850101", "20261227").unwrap();
    assert_eq!(cursor.window_units, 665);
    assert_eq!(cursor.page_size, 100);
    let mut labels = Vec::new();
    let mut date = DateTime::from_timestamp(cursor.start, 0).unwrap().date_naive();
    let end = DateTime::from_timestamp(cursor.end, 0).unwrap().date_naive();
    while date <= end {
        labels.push(date.format("%Y%m%d").to_string());
        date = index_next_bucket("W", date);
    }
    assert!(labels.len() > 2000);
    let expected: BTreeSet<_> = labels
        .iter()
        .map(|d| {
            NaiveDate::parse_from_str(d, "%Y%m%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        })
        .collect();
    let mut seen = BTreeSet::new();
    let mut pages = 0;
    while !cursor.finished() {
        cursor.check_period_bounds("W").unwrap();
        let window_start = cursor.window_start;
        let inner_end = cursor.inner_end;
        let rows: Vec<_> = labels
            .iter()
            .filter(|d| {
                let ts = NaiveDate::parse_from_str(d, "%Y%m%d")
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp();
                ts >= window_start && ts <= inner_end
            })
            .map(|d| {
                NaiveDate::parse_from_str(d, "%Y%m%d")
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp()
            })
            .collect::<Vec<_>>();
        assert!(rows.len() < cursor.page_size, "one W window fits in one page");
        let raw_count = rows.len();
        let oldest = rows.iter().copied().min();
        seen.extend(rows);
        cursor.advance("W", raw_count, oldest, None);
        pages += 1;
        cursor.check_period_bounds("W").unwrap();
        assert_eq!(cursor.window_start, Cursor::bucket_start("W", cursor.window_start));
        assert_eq!(cursor.window_end, Cursor::bucket_end("W", cursor.window_end));
        assert_eq!(cursor.inner_end, Cursor::bucket_end("W", cursor.inner_end));
        assert!(pages <= 25, "42-year W walk must not regress to 42 pages");
    }
    assert!(
        (20..=25).contains(&pages),
        "window_units=665 must finish the 42-year W walk within 25 pages: {pages}"
    );
    assert_eq!(seen, expected);
}

#[test]
fn d573_execution_cap_is_131072_and_journal_uses_it() {
    assert_eq!(EXECUTION_CAP, 131_072);
    let journal = Journal::new("W", "19850101", "20261227").unwrap();
    assert_eq!(journal.execution_cap, 131_072);
    assert_eq!(journal.cursor.window_units, 665);
}

#[test]
fn page_failure_evidence_parses_from_standard_error_envelope() {
    let sha = "a".repeat(64);
    let body = json!({"code":"service_unavailable","message":"KIS public page fetch failed",
        "details":{"error":"KIS public page fetch failed","page_failure":{"http_status":500,"msg_cd":"EGW00201","classification":"http","body_sha256":sha}}}).to_string();
    let f = PageFetchFailure::new("http", Some(503), Some("17"), Some(body.as_bytes()));
    assert_eq!(f.provider["http_status"], 500);
    assert_eq!(f.provider["msg_cd"], "EGW00201");
    assert_eq!(f.provider["classification"], "http");
    assert_eq!(f.provider["body_sha256"], sha.as_str());
}

fn bt121_pending(cursor: &Cursor) -> Pending {
    Pending {
        provider: crate::candle_ingestion::ProviderProof::default(),
        page: PageProof {
            request: serde_json::json!({}),
            response_hash: String::new(),
            provider_document_id: String::new(),
            reason: String::new(),
            cursor_before: cursor.clone(),
            cursor_after: cursor.clone(),
        },
    }
}

#[test]
fn bt121_run_budget_resets_only_for_a_walk_that_stopped_at_the_cap() {
    let spent = |termination: Option<Termination>| {
        let mut journal = Journal::new("1m", "20260908", "20260911").unwrap();
        journal.calls = 7;
        journal.deadline_utc = 1;
        journal.cursor.termination = termination;
        journal
    };
    // Both cap outcomes reset the per-run counters and keep the cursor.
    for cap in [Termination::CapReached, Termination::RangeUnverified] {
        let mut journal = spent(Some(cap));
        let cursor = journal.cursor.inner_end;
        assert!(journal.reset_run_budget_for_resume());
        assert_eq!((journal.calls, journal.cursor.termination), (0, None));
        assert!(journal.deadline_utc > 1);
        assert_eq!(journal.cursor.inner_end, cursor);
    }
    // Every other state stays exactly as it was.
    let mut pending = spent(Some(Termination::CapReached));
    pending.pending = Some(bt121_pending(&pending.cursor));
    let mut staged = spent(Some(Termination::RangeUnverified));
    staged.staged.push(bt121_pending(&staged.cursor));
    for mut journal in [
        pending,
        staged,
        spent(Some(Termination::NoProgress)),
        spent(Some(Termination::RangeComplete)),
        spent(None),
    ] {
        let termination = journal.cursor.termination;
        assert!(!journal.reset_run_budget_for_resume());
        assert_eq!((journal.calls, journal.deadline_utc, journal.cursor.termination), (7, 1, termination));
    }
}

#[test]
fn bt168_stage3_prepare_page_avoids_duplicate_persist_provider_proof() {
    let root_dir = crate::test_temp::TestTempDir::new("bt168-stage3-proof-dedup");
    let root = root_dir.to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    let root_str = root.to_str().unwrap();
    crate::provider_bad_rows::tests::initialize(root_str);
    let task = UpdateTask {
        venue: "krx".into(),
        code: "005930".into(),
        period: "D".into(),
        key: "fixture".into(),
        catch_up: None,
    };
    let cursor = Cursor::new("D", "20030102", "20030104").unwrap();
    let rows = (2..=4)
        .map(|day| {
            json!({
                "stck_bsop_date": format!("2003010{day}"),
                "stck_oprc": "100",
                "stck_hgpr": "110",
                "stck_lwpr": "90",
                "stck_clpr": "105",
                "acml_vol": "1"
            })
        })
        .collect::<Vec<_>>();
    let raw = json!({"rt_cd": "0", "output2": rows}).to_string();
    let envelope = json!({
        "raw_response": raw,
        "response_sha256": crate::candle_csv::sha(raw.as_bytes())
    });
    crate::candle_provenance::reset_provenance_fsync_count();
    crate::provider_bad_rows::ingestion::reset_classify_proof_persist_calls();
    let pending =
        prepare_page_inner(root_str, &task, &cursor, 200, &envelope, Some(root_str)).unwrap();
    let prov_fsync = crate::candle_provenance::provenance_fsync_count();
    eprintln!("BT168_STAGE3_PROV_FSYNC prepare_page={prov_fsync}");
    assert_eq!(
        crate::provider_bad_rows::ingestion::classify_proof_persist_calls(),
        0,
        "classify must reuse the pre-persisted proof document"
    );
    let proofs_dir = root.join("candle-ingestion/provider-proofs");
    let mut documents = std::fs::read_dir(&proofs_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    documents.sort();
    assert_eq!(
        documents.len(),
        2,
        "only the pre and post provider-proof documents may exist: {documents:?}"
    );
    assert!(
        documents
            .iter()
            .any(|name| name.to_string_lossy().contains(&pending.provider.response_hash)),
        "{documents:?}"
    );
    assert_eq!(pending.page.provider_document_id.len(), 64);
    assert_eq!(
        prov_fsync, 4,
        "pre+post immutable proof documents need exactly file+parent fsync each"
    );
    std::fs::remove_dir_all(&root).unwrap();

    // A direct classify_stock_page caller has no pre-persisted document and
    // must still persist and verify the provider proof itself.
    let standalone_dir = crate::test_temp::TestTempDir::new("bt168-stage3-proof-standalone");
    let standalone = standalone_dir.to_path_buf();
    std::fs::create_dir_all(&standalone).unwrap();
    let standalone_str = standalone.to_str().unwrap();
    let raw = json!({"rt_cd": "0", "output2": rows}).to_string();
    let mut proof = crate::candle_ingestion::ProviderProof {
        provider: "kis".into(),
        endpoint_tr: "FHKST03010100".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        raw_response: raw.clone(),
        response_at: "2003-01-05T00:00:00Z".into(),
        http_status: 200,
        ..Default::default()
    };
    crate::provider_bad_rows::ingestion::reset_classify_proof_persist_calls();
    let page =
        classify_stock_page(standalone_str, "kis-page", &task, &cursor, &mut proof, false, None)
            .unwrap();
    assert_eq!(page.labels.len(), 3);
    assert_eq!(
        crate::provider_bad_rows::ingestion::classify_proof_persist_calls(),
        1,
        "standalone classify must persist its own proof"
    );
    assert_eq!(
        std::fs::read_to_string(standalone.join(&proof.raw_response_ref)).unwrap(),
        raw
    );
    let documents = std::fs::read_dir(standalone.join("candle-ingestion/provider-proofs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(documents.len(), 1);
    let proof_bytes = std::fs::read(&documents[0]).unwrap();
    let stored: crate::candle_ingestion::ProviderProof =
        serde_json::from_slice(&proof_bytes).unwrap();
    assert_eq!(stored.response_hash, proof.response_hash);
    assert!(crate::candle_csv::sha(&proof_bytes).len() == 64);
    std::fs::remove_dir_all(&standalone).unwrap();
}
