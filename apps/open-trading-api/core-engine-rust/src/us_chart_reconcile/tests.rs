//! UC-3 대조·재수집 테스트. 합성 데이터와 localhost 모의 coordinator 만 쓴다 —
//! 실제 LS/KIS·운영 데이터에 닿지 않는다.

use super::*;
use crate::candle::Candle;
use crate::candle_ingestion::{EndProof, ProviderProof};
use axum::extract::{Path as AxumPath, Query as AxumQuery, State as AxumState};

#[tokio::test]
async fn unit2_uc3_accounts_numeric_rows_before_parse_errors_and_empty_guards() {
    for all_bad in [false,true] {
        let root_dir = root("unit2-badrow");
        let root = root_dir.as_str().to_owned();let _owner=crate::series_ledger_store::test_owner(&root);
        // Physical-id-less ingest is a legacy-coordinate contract; keep it explicit.
        let anchor = std::path::Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        crate::provider_bad_rows::tests::initialize(&root);
        let rows=vec![candle_m("20260902","1000",100.),candle_m("20260902","1001",100.),candle_m("20260902","1002",100.)];
        let mut payload=g3203_payload(&rows);
        for (n,row) in payload["g3203OutBlock1"].as_array_mut().unwrap().iter_mut().enumerate() {if all_bad || n==0 {row["open"]=json!("malformed");}}
        let responder:Responder=Arc::new(move |_|(200,payload.clone()));let mock=mock(responder,None).await;
        let state=engine(&root,Some(&mock.base));
        let report=recollect(&state,&RecollectSpec{symbol:"UCMIN".into(),exchcd:"82".into(),period:"1m".into(),from:"20260902".into(),to:"20260902".into(),obligations:vec![],store_only:vec![],execution_window:None},chrono::Utc::now().timestamp()).await;
        assert!(report.error.is_none(),"{report:?}");assert_eq!(report.outcome,"provider_gap_unhandled");
        assert_eq!(report.merged_rows,if all_bad {0} else {2});assert_eq!(report.unhandled_gaps,if all_bad {3} else {1});
        assert_eq!(mock.seen.lock().unwrap().len(),1);
        let stored=crate::candle_csv::read(&store_path(&root,"1m","UCMIN").unwrap()).unwrap();
        assert_eq!(stored.len(),if all_bad {0} else {2});
        if all_bad {assert!(!store_path(&root,"1m","UCMIN").unwrap().exists());}
        mock.server.abort();let _=std::fs::remove_dir_all(root);
    }
}

// --- 공용 도우미 -----------------------------------------------------------------

fn d(raw: &str) -> NaiveDate {
    parse_date(raw).unwrap()
}

fn daily_bar(date: &str, close: f64, basis: &str, source: &str) -> Bar {
    let ts = us_session::local_yyyymmdd_hhmmss_to_epoch(date, "");
    Bar {
        key: daily_key(ts, "D").unwrap(),
        ts,
        trading_date: date.into(),
        open: 100.0,
        high: 110.0,
        low: 90.0,
        close,
        volume: 1_000.0,
        source: source.into(),
        price_basis: basis.into(),
    }
}

fn candle_d(date: &str, close: f64) -> OverseasCandle {
    OverseasCandle {
        ts: us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""),
        local_date: date.into(),
        local_time: String::new(),
        trading_date: us_session::hyphenate_yyyymmdd(date),
        session: None,
        open: 100.0,
        high: 110.0,
        low: 90.0,
        close,
        volume: 1_000.0,
        amount: 0.0,
    }
}

/// 분봉 한 개(구간 시작 라벨 `hhmm`, 현지 ET).
fn candle_m(local_date: &str, hhmm: &str, close: f64) -> OverseasCandle {
    let time = format!("{hhmm}00");
    let state = us_session::from_local(local_date, &time).unwrap();
    OverseasCandle {
        ts: us_session::local_yyyymmdd_hhmmss_to_epoch(local_date, &time),
        local_date: local_date.into(),
        local_time: time,
        trading_date: state.trading_date,
        session: Some(state.code),
        open: close,
        high: close + 1.0,
        low: close - 1.0,
        close,
        volume: 10.0,
        amount: 0.0,
    }
}

fn api_rows(candles: Vec<OverseasCandle>, end_signal: bool) -> ApiRows {
    ApiRows {
        tr: "g3204".into(),
        candles,
        end_signal,
        truncated: !end_signal,
        ..Default::default()
    }
}

/// 달력이 모두 개장인 합성 root 에서 `settled` 로부터 거꾸로 `n` 거래일(오름차순).
fn trading_days(calendar: &TradingCalendar, settled: NaiveDate, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = settled;
    while out.len() < n {
        if calendar.is_trading(cursor) {
            out.push(fmt_date(cursor));
        }
        cursor = cursor.pred_opt().unwrap();
    }
    out.reverse();
    out
}

/// D 저장 확정(다음 평일 09:30 ET)이 분봉 확정(20:00 ET)과 갈라지는 구간의 고정 시각.
/// 2026-12-08(화) 21:00 ET = 2026-12-09(수) 11:00 KST — 이때 분봉 기준 최신 확정은
/// 12-08 이지만 D 기준 저장 확정은 12-07 이다. 벽시계에 기대지 않고 그 구간을 재현한다.
fn daily_gap_now() -> i64 {
    us_session::local_yyyymmdd_hhmmss_to_epoch("20261208", "210000")
}

/// 일봉(D) 저장 확정 거래일. 분봉 경계(`latest_settled`)로 일봉 픽스처를 시드하지 않는다.
fn daily_settled(calendar: &TradingCalendar, now: i64) -> NaiveDate {
    calendar.latest_settled_for_period("D", now).unwrap()
}

fn root(tag: &str) -> crate::test_temp::TestTempDir {
    crate::test_temp::TestTempDir::new(&format!("uc3-{tag}"))
}

const PAUSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

async fn wait_for_pause<T>(reached: &tokio::sync::Notify, task: &mut tokio::task::JoinHandle<T>) {
    tokio::select! {
        _ = reached.notified() => {}
        result = &mut *task => match result {
            Ok(_) => panic!("task finished before reaching the pause hook"),
            Err(error) => panic!("task failed before reaching the pause hook: {error}"),
        },
        _ = tokio::time::sleep(PAUSE_TIMEOUT) => {
            task.abort();
            panic!("task did not reach the pause hook within {PAUSE_TIMEOUT:?}");
        }
    }
}

async fn join_after_pause<T>(mut task: tokio::task::JoinHandle<T>) -> T {
    match tokio::time::timeout(PAUSE_TIMEOUT, &mut task).await {
        Ok(result) => result.expect("task failed after releasing the pause hook"),
        Err(_) => {
            task.abort();
            panic!("task did not finish within {PAUSE_TIMEOUT:?} after releasing the pause hook");
        }
    }
}

#[tokio::test(start_paused = true)]
#[should_panic(expected = "task finished before reaching the pause hook")]
async fn wait_for_pause_fails_on_early_task_exit() {
    let reached = tokio::sync::Notify::new();
    let mut task = tokio::spawn(async {});
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        wait_for_pause(&reached, &mut task),
    )
    .await
    .expect("task exit must be detected before the pause timeout");
}

/// C3: 차트 대조 재수집도 수집 대상만 받는다 — 시험 종목을 매니페스트·대상(전체)에 둔다.
const UC3_SYMBOLS: &[&str] = &[
    "UCCAP", "UCCAPD", "UCCOOL", "UCDAY", "UCFAIL", "UCFP", "UCLATE", "UCMIN", "UCMINUTE",
    "UCMISS", "UCREAD", "UCREG", "UCRETRY", "UCSHALLOW", "UCSPAWN", "UCSTALE", "UCW7A", "UCW7B",
    "UCW7BAD", "UCW7C", "UCW7D", "UCW7E", "UCW7F", "UCW7G", "UCW7H", "UCW7I", "UCW7J", "UCW7K",
    "UCW7L", "UCW8A",
];

fn engine(root: &str, ls: Option<&str>) -> Arc<EngineState> {
    crate::collection_targets::test_admit(root, &[], UC3_SYMBOLS);
    let candle_ingestion =
        Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap());
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

        http: reqwest::Client::new(),

        ls_auth: ls.map(crate::ls_rest::LsAuth::test_fixture_at),
        candle_ingestion,
        data_root: root.to_string(),
        gateway_internal_url: "http://127.0.0.1:1".into(),

        backtest_jobs: crate::backtester::JobStore::new(),

    })
}

fn synthetic_proof(tr: &str) -> ProviderProof {
    ProviderProof {
        provider: "ls".into(),
        endpoint_tr: tr.into(),
        request_date_start: "20260101".into(),
        request_date_end: "20261231".into(),
        request_hash: crate::candle_csv::sha(format!("uc3 seed {tr}").as_bytes()),
        raw_response: SYNTHETIC_RAW.into(),
        response_hash: crate::candle_csv::sha(SYNTHETIC_RAW.as_bytes()),
        end_proof: Some(EndProof::TrContN),
        ..Default::default()
    }
}
// Unit 2: merge_write classifies the captured raw response, which must carry the row block.
const SYNTHETIC_RAW: &str = "{\"rsp_cd\":\"00000\",\"g3203OutBlock1\":[],\"g3204OutBlock1\":[]}";

async fn seed(root: &str, period: &str, symbol: &str, bars: &[Candle]) {
    // These reconcile fixtures assert the legacy `{symbol}.csv` coordinate;
    // an existing legacy CSV keeps `LegacyV0` (D511 initializes only empty).
    if matches!(
        crate::us_ticker_identity::coords::detect_layout(root).unwrap(),
        crate::us_ticker_identity::coords::UsStoreLayout::Empty
    ) {
        let anchor = std::path::Path::new(root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    }
    if !crate::provider_bad_rows::path(root).exists() {
        crate::provider_bad_rows::tests::initialize(root);
    }
    let tr = if is_minute(period) { "g3203" } else { "g3204" };
    crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(synthetic_proof(tr));
        crate::us_candle_store::merge_write(root, period, symbol, bars)
            .await
            .unwrap();
    })
    .await;
}

fn store_candle_d(date: &str, close: f64) -> Candle {
    Candle::new(
        us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""),
        100.0,
        110.0,
        90.0,
        close,
        1_000.0,
    )
}

fn journal(root: &str) -> Vec<Value> {
    // Product journal appends one full line under JOURNAL_LOCK and fdatasyncs
    // before releasing it. Take the same lock so a background reconcile task
    // finishing a write cannot be observed as a truncated final line.
    let _writes_done = super::JOURNAL_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::fs::read_to_string(journal_path(root))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// 모의 coordinator. `/v2/execute` 요청을 기록하고, `respond` 가 만든 본문을 돌려준다.
struct Mock {
    base: String,
    seen: Arc<Mutex<Vec<Value>>>,
    server: tokio::task::JoinHandle<()>,
}

type Responder = Arc<dyn Fn(&Value) -> (u16, Value) + Send + Sync>;

async fn mock(respond: Responder, gate: Option<Arc<tokio::sync::Semaphore>>) -> Mock {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured = seen.clone();
    let app = axum::Router::new().route(
        "/v2/execute",
        axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
            let captured = captured.clone();
            let respond = respond.clone();
            let gate = gate.clone();
            async move {
                captured.lock().unwrap().push(request.clone());
                if let Some(gate) = gate {
                    let _permit = gate.acquire().await.unwrap();
                }
                let (status, payload) = respond(&request);
                axum::Json(json!({
                    "request_id": request["request_id"], "tr": request["tr"],
                    "status": status, "headers": {"tr_cont": "N"}, "payload": payload,
                    "sent_at": "2026-09-27T00:00:00Z", "attempts": 1,
                    "result": if status == 200 {"success"} else {"retryable"},
                    "outcome_unknown": false, "error": null
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Mock {
        base: format!("http://{address}"),
        seen,
        server,
    }
}

fn g3204_payload(rows: &[(String, f64)]) -> Value {
    json!({
        "rsp_cd": "00000",
        "g3204OutBlock": {"cts_date": "", "cts_info": ""},
        "g3204OutBlock1": rows.iter().map(|(date, close)| json!({
            "date": date, "open": "100", "high": "110", "low": "90",
            "close": close.to_string(), "volume": "1000"
        })).collect::<Vec<_>>(),
    })
}

/// LS g3203 원문은 구간 **끝** 라벨이다 — 시작 라벨 봉을 1분 뒤 라벨로 싣는다.
fn g3203_payload(rows: &[OverseasCandle]) -> Value {
    json!({
        "rsp_cd": "00000",
        "g3203OutBlock": {"cts_date": "", "cts_time": ""},
        "g3203OutBlock1": rows.iter().rev().map(|c| {
            let (date, time) = us_session::local_yyyymmdd_hhmmss_from_epoch(c.ts + 60);
            json!({"date": date, "loctime": time, "open": c.open.to_string(),
                "high": c.high.to_string(), "low": c.low.to_string(),
                "close": c.close.to_string(), "exevol": c.volume.to_string()})
        }).collect::<Vec<_>>(),
    })
}

fn obs(
    symbol: &str,
    timeframe: &str,
    api: Option<ApiRows>,
    store_error: Option<&str>,
) -> Observation {
    Observation {
        symbol: symbol.into(),
        exchcd: "82".into(),
        timeframe: timeframe.into(),
        api,
        store_error: store_error.map(str::to_string),
        now: chrono::Utc::now().timestamp(),
    }
}

// --- 순수 판정 -----------------------------------------------------------------

/// 다섯 분류 중 겹침 안의 세 분류와 정규화(라벨·기준·원천).
#[test]
fn uc3_classifies_overlap_with_normalized_label_basis_and_source() {
    let api = ApiWindow {
        bars: vec![
            daily_bar("20260915", 101.0, "adjusted", "ls"),
            daily_bar("20260916", 102.0, "adjusted", "ls"),
            daily_bar("20260917", 103.0, "adjusted", "ls"),
            daily_bar("20260918", 104.0, "adjusted", "ls"),
            daily_bar("20260921", 105.0, "adjusted", "ls"),
            daily_bar("20260922", 106.0, "adjusted", "ls"),
        ],
        range: Some(("20260915".into(), "20260922".into())),
        ..Default::default()
    };
    // 과도기 KST 자정 스탬프(UTC 전날 15:00)는 같은 날짜 봉으로 정규화된다.
    let kst_midnight = us_session::local_yyyymmdd_hhmmss_to_epoch("20260915", "") - 9 * 3600;
    let mut kst = daily_bar("20260915", 101.0, "adjusted", "ls");
    kst.ts = crate::candle_store::normalize_daily_ts(kst_midnight);
    kst.key = daily_key(kst_midnight, "D").unwrap();
    assert_eq!(kst.key, api.bars[0].key, "time label normalization");
    let store = vec![
        kst,
        daily_bar("20260916", 999.0, "adjusted", "ls"), // 가격 차이
        daily_bar("20260917", 103.0, "unknown", "legacy_unattributed"), // 기준 미확인 → 값 일치
        daily_bar("20260918", 104.0, "adjusted", "kis"), // 원천만 다름 → 일치
        daily_bar("20260919", 50.0, "adjusted", "ls"),  // 저장본 전용
        daily_bar("20260922", 106.0, "provider_official", "ls"), // 기준 불일치
    ];
    let cmp = classify(&api, Ok(&store), Some("20260922"));
    assert_eq!(cmp.outcome, "compared");
    assert_eq!(
        cmp.counts,
        Counts {
            matched: 3,
            price_mismatch: 2,
            api_only: 1,
            store_only: 1
        }
    );
    let kinds: Vec<(Kind, String, Vec<&str>)> = cmp
        .findings
        .iter()
        .map(|f| (f.kind, f.trading_date.clone().unwrap(), f.fields.clone()))
        .collect();
    assert!(kinds.contains(&(Kind::PriceMismatch, "20260916".into(), vec!["close"])));
    assert!(kinds.contains(&(Kind::PriceMismatch, "20260922".into(), vec!["price_basis"])));
    assert!(kinds.contains(&(Kind::ApiOnly, "20260921".into(), vec![])));
    assert!(kinds.contains(&(Kind::StoreOnly, "20260919".into(), vec![])));
    assert_eq!(cmp.earliest_repair.as_deref(), Some("20260916"));
    assert_eq!(cmp.store_only_keys.len(), 1);
    assert!(!cmp.store_behind);
    // 기준 미확인 legacy 행이 값이 다르면 표식과 함께 가격 차이다.
    let legacy = vec![daily_bar("20260917", 1.0, "unknown", "legacy_unattributed")];
    let only = ApiWindow {
        bars: vec![api.bars[2].clone()],
        range: Some(("20260917".into(), "20260917".into())),
        ..Default::default()
    };
    let cmp = classify(&only, Ok(&legacy), Some("20260917"));
    assert!(cmp.findings[0].basis_unverified);
    assert_eq!(cmp.findings[0].kind, Kind::PriceMismatch);
}

/// 나머지 두 분류: 읽기 실패와 겹침 없음(두 경우).
#[test]
fn uc3_classifies_read_failure_and_no_overlap() {
    let api = ApiWindow {
        bars: vec![daily_bar("20260922", 1.0, "adjusted", "ls")],
        range: Some(("20260922".into(), "20260922".into())),
        ..Default::default()
    };
    let failed = classify(
        &api,
        Err("historical_data_unavailable: proved store conversion is empty"),
        Some("20260812"),
    );
    assert_eq!(failed.outcome, "read_failed");
    assert_eq!(failed.findings[0].kind, Kind::ReadFailed);
    assert!(failed.store_behind);

    let empty_api = classify(&ApiWindow::default(), Ok(&[]), Some("20260922"));
    assert_eq!(empty_api.outcome, "no_overlap");
    assert_eq!(
        empty_api.findings[0].reason.as_deref(),
        Some("api_settled_window_empty")
    );
    assert!(!empty_api.store_behind, "nothing observed → no action");

    let behind = classify(&api, Ok(&[]), Some("20260812"));
    assert_eq!(behind.outcome, "no_overlap");
    assert!(behind.store_behind);
    assert_eq!(
        behind.findings[0].reason.as_deref(),
        Some("store_ends_before_api_window")
    );
    // 저장본은 창 뒤까지 있는데 창 안에 행이 없으면 겹침 없음이 아니라 API 전용이다.
    let hole = classify(&api, Ok(&[]), Some("20260925"));
    assert_eq!(hole.counts.api_only, 1);
}

/// 기간봉 저장 확정은 분봉 거래일(ET 20:00)보다 하루 늦은 `next_weekday 09:30 ET`
/// 다. 대조 창이 이 차이를 따라간다.
#[test]
fn uc3_daily_settled_date_uses_next_weekday_0930_boundary() {
    let calendar = TradingCalendar::with_closed([]);
    // 2026-12-07(월) 20:05 ET — 분봉은 12-07 까지, 기간봉 저장 확정은 12-04 까지.
    let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20261207", "200500");
    assert_eq!(
        fmt_date(calendar.latest_settled_for_period("1m", now).unwrap()),
        "20261207"
    );
    assert_eq!(
        fmt_date(calendar.latest_settled_for_period("D", now).unwrap()),
        "20261204"
    );
    assert_eq!(
        fmt_date(calendar.latest_settled_for_period("W", now).unwrap()),
        "20261204"
    );
}

/// 픽스처 고정 시각이 20:00~09:30 ET 구간에 있고, 분봉 확정과 D 저장 확정이 실제로
/// 갈라지는지 명시 단언한다(이 전제가 깨지면 아래 D 시험들의 의미도 바뀐다).
#[test]
fn uc3_daily_gap_fixture_clock_sits_between_20et_and_next_0930et() {
    let calendar = TradingCalendar::with_closed([]);
    let now = daily_gap_now();
    assert_eq!(fmt_date(calendar.latest_settled(now).unwrap()), "20261208");
    assert_eq!(fmt_date(daily_settled(&calendar, now)), "20261207");
    assert_ne!(
        calendar.latest_settled(now).unwrap(),
        daily_settled(&calendar, now)
    );
}

/// 현재봉(미정산 거래일)·부분 가능 구간은 교정 입력에서 빠진다.
#[test]
fn uc3_excludes_current_bar_and_partial_oldest_from_correction_input() {
    // 2026-09-23(수) 21:00 ET = 09-24 거래일 주간거래 진행 중. 확정 = 09-23.
    let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260923", "210000");
    let calendar = TradingCalendar::with_closed([]);
    let settled = calendar.latest_settled(now).unwrap();
    assert_eq!(fmt_date(settled), "20260923");
    let minute = ApiRows {
        tr: "g3203".into(),
        candles: vec![
            candle_m("20260922", "1500", 1.0), // 가장 이른 거래일(09-22) — 부분일 수 있음
            candle_m("20260922", "2030", 2.0), // 09-23 거래일 주간거래
            candle_m("20260923", "1000", 3.0), // 09-23 정규장
            candle_m("20260923", "2045", 4.0), // 09-24 거래일(현재) — 제외
        ],
        end_signal: false,
        truncated: true,
        ..Default::default()
    };
    let window = api_window(&minute, "1m", now, settled);
    assert_eq!(window.excluded_current, 1);
    assert_eq!(window.dropped_partial.as_deref(), Some("20260922"));
    assert_eq!(
        window.range,
        Some(("20260923".to_string(), "20260923".to_string()))
    );
    assert_eq!(
        window.bars.len(),
        2,
        "daytime row belongs to trading date 09-23"
    );
    // 연속조회가 끝을 알렸으면 가장 이른 거래일도 쓴다.
    let mut ended = minute.clone();
    ended.end_signal = true;
    ended.truncated = false;
    assert_eq!(api_window(&ended, "1m", now, settled).bars.len(), 3);

    // D: 오늘(미정산) 봉 제외.
    let daily = api_rows(
        vec![
            candle_d("20260922", 1.0),
            candle_d("20260923", 2.0),
            candle_d("20260924", 3.0),
        ],
        true,
    );
    // D: 09-23(수) 봉은 익일 09:30 ET 에 확정되므로 21:00 ET 에는 아직 제외된다.
    let daily_settled = calendar.latest_settled_for_period("D", now).unwrap();
    let window = api_window(&daily, "D", now, daily_settled);
    assert_eq!(window.excluded_current, 2);
    assert_eq!(window.bars.len(), 1);
    // W: 진행 중 주 제외 + 가장 이른 버킷(부분 가능) 제외.
    let weekly = api_rows(
        vec![
            candle_d("20260904", 1.0),
            candle_d("20260911", 2.0),
            candle_d("20260918", 3.0),
            candle_d("20260923", 4.0),
        ],
        true,
    );
    let window = api_window(&weekly, "W", now, settled);
    assert_eq!(window.excluded_current, 1);
    assert_eq!(window.dropped_partial.as_deref(), Some("20260904"));
    assert_eq!(
        window.range,
        Some(("20260911".to_string(), "20260918".to_string()))
    );
}

/// 재수집 창은 캘린더일이 아니라 거래일(주말·원장 휴장 제외)로 센다.
#[test]
fn uc3_recollection_window_counts_trading_days_and_never_leaves_a_hole() {
    // 2026-09-21(월)을 휴장으로 둔 달력. 확정 끝 = 09-23(수).
    let calendar = TradingCalendar::with_closed([d("20260921")]);
    let end = Some(d("20260923"));
    let mismatch = |date: &str| Comparison {
        outcome: "compared",
        window: None,
        counts: Counts {
            price_mismatch: 1,
            ..Default::default()
        },
        findings: vec![],
        earliest_repair: Some(date.into()),
        store_behind: false,
        repair_keys: vec![1],
        store_only_keys: vec![],
        store_only_dates: vec![],
    };
    // 09-18(금) ~ 09-23(수): 금·화·수 = 3거래일(주말·휴장 제외, 캘린더 6일).
    assert_eq!(
        plan(&mismatch("20260918"), Some("20260923"), &calendar, end, 5),
        Decision::Recollect {
            from: "20260918".into(),
            to: "20260923".into(),
            trading_days: 3,
            beyond_cap_unrepaired: None
        }
    );
    // 상한 3거래일 → 시작은 09-18, 그보다 이른 09-16 차이는 미수리로 남긴다.
    assert_eq!(
        plan(&mismatch("20260916"), Some("20260923"), &calendar, end, 3),
        Decision::Recollect {
            from: "20260918".into(),
            to: "20260923".into(),
            trading_days: 3,
            beyond_cap_unrepaired: Some("20260916".into())
        }
    );
    let behind = Comparison {
        outcome: "no_overlap",
        store_behind: true,
        ..mismatch("20260923")
    };
    let behind = Comparison {
        counts: Counts::default(),
        earliest_repair: None,
        ..behind
    };
    // 저장 끝 09-17(목) → 다음 거래일 09-18 부터(구멍 없음).
    assert_eq!(
        plan(&behind, Some("20260917"), &calendar, end, 5),
        Decision::Recollect {
            from: "20260918".into(),
            to: "20260923".into(),
            trading_days: 3,
            beyond_cap_unrepaired: None
        }
    );
    // 저장 끝 09-18(금) → 다음 거래일은 휴장 09-21 을 건너 09-22.
    assert!(matches!(
        plan(&behind, Some("20260918"), &calendar, end, 5),
        Decision::Recollect { ref from, .. } if from == "20260922"
    ));
    // 뒤처짐이 상한 밖이면 부분 적재로 구멍을 만들지 않는다.
    assert_eq!(
        plan(&behind, Some("20260812"), &calendar, end, 5),
        Decision::DeferredBeyondCap {
            needed_from: "20260813".into(),
            cap_from: "20260916".into()
        }
    );
    assert_eq!(
        plan(&behind, None, &calendar, end, 5),
        Decision::DeferredNoStore
    );
    assert_eq!(
        plan(&behind, Some("20260923"), &calendar, end, 5),
        Decision::DeferredTailFresh
    );
    // 저장본 전용만 있으면 재수집하지 않는다(G4: 미해결로 유지).
    let store_only = Comparison {
        counts: Counts {
            store_only: 1,
            ..Default::default()
        },
        earliest_repair: None,
        repair_keys: vec![],
        ..mismatch("20260923")
    };
    assert_eq!(
        plan(&store_only, Some("20260923"), &calendar, end, 5),
        Decision::NotNeeded
    );
}

/// 같은 (종목·주기) intent 는 진행 중이면 억제·합류, 끝나면 재시도 대기. 합류한 관측과
/// 이번 시도의 미해결 교정 의무는 후속 창으로 넘어간다(F02).
#[test]
fn uc3_intent_registry_suppresses_duplicates_merges_and_cools_down() {
    let key = intent_key("UCREG", "D");
    let w = |a: &str, b: &str| (a.to_string(), b.to_string());
    let ob = |date: &str| Obligation {
        key: date.parse().unwrap(),
        trading_date: date.into(),
        kind: Kind::ApiOnly,
        fingerprint: String::new(),
    };
    let now = 1_000;
    assert_eq!(
        submit(
            &key,
            w("20260916", "20260923"),
            &[ob("20260916")],
            "20260901",
            now
        ),
        Submit::Submitted
    );
    assert_eq!(
        submit(&key, w("20260918", "20260923"), &[], "20260901", now),
        Submit::SuppressedDuplicate
    );
    // 창은 덮이지만 새 교정 의무가 있으면 잃지 않도록 후속에 합류한다.
    assert_eq!(
        submit(
            &key,
            w("20260918", "20260923"),
            &[ob("20260918")],
            "20260901",
            now
        ),
        Submit::MergedFollowup
    );
    assert_eq!(
        submit(
            &key,
            w("20260911", "20260923"),
            &[ob("20260911")],
            "20260901",
            now
        ),
        Submit::MergedFollowup
    );
    assert_eq!(
        submit(
            &key,
            w("20260914", "20260923"),
            &[ob("20260918")],
            "20260901",
            now
        ),
        Submit::SuppressedDuplicate,
        "covered by the queued follow-up"
    );
    assert_eq!(intent_gate(&key, now), Some(Submit::SuppressedDuplicate));
    // 이번 시도에서 풀지 못한 09-16 의무는 후속 창(시작 확장)과 함께 넘어간다.
    let follow = finish(&key, now, vec![ob("20260916")]).unwrap();
    let (window, obligations) = (follow.window, follow.obligations);
    assert!(follow.beyond_cap.is_empty());
    assert_eq!(window, w("20260911", "20260923"));
    assert_eq!(
        obligations
            .iter()
            .map(|o| o.trading_date.as_str())
            .collect::<Vec<_>>(),
        vec!["20260911", "20260916", "20260918"]
    );
    assert_eq!(finish(&key, now, vec![]), None);
    assert!(matches!(
        intent_gate(&key, now + 1),
        Some(Submit::SuppressedCooldown { .. })
    ));
    assert!(matches!(
        submit(&key, w("20260916", "20260923"), &[], "20260901", now + 1),
        Submit::SuppressedCooldown { .. }
    ));
    assert_eq!(intent_gate(&key, now + cooldown_secs() + 1), None);
    assert_eq!(
        submit(
            &key,
            w("20260916", "20260923"),
            &[],
            "20260901",
            now + cooldown_secs() + 1
        ),
        Submit::Submitted
    );
    assert_eq!(
        submit(
            &intent_key("UCREG", "1m"),
            w("20260923", "20260923"),
            &[],
            "20260901",
            now
        ),
        Submit::Submitted,
        "different period is a different intent"
    );
}

// --- 실제 저장·재수집 경로 ---------------------------------------------------------

/// 가격 차이·API 전용은 background lane 재수집으로 고쳐지고 원장·proof·캐시를 거친
/// 실제 재조회(라우트)가 API 값과 일치한다. 저장본 전용 행은 지워지지 않고 미해결로 남는다.
#[tokio::test]
async fn uc3_daily_recollection_repairs_through_ledger_proof_cache_and_route() {
    let root_dir = root("daily-repair");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 25);
    let symbol = "UCDAY";
    // 저장본: 25거래일. 뒤에서 4번째 = 가격 오류, 뒤에서 3번째 = 누락, 뒤에서 6번째 =
    // API 에 없는 저장본 전용 행.
    let wrong = days[21].clone();
    let missing = days[22].clone();
    let store_only = days[19].clone();
    let seeded: Vec<Candle> = days
        .iter()
        .filter(|day| **day != missing)
        .map(|day| store_candle_d(day, if *day == wrong { 105.0 } else { 100.0 }))
        .collect();
    seed(&root, "D", symbol, &seeded).await;
    let api_days: Vec<(String, f64)> = days[15..]
        .iter()
        .filter(|day| **day != store_only)
        .map(|day| (day.clone(), if *day == wrong { 101.5 } else { 100.0 }))
        .collect();
    let responder: Responder = {
        let api_days = api_days.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&api_days)))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));

    // 교정 전 라우트 조회가 차트 캐시를 채운다(교정 뒤 캐시 무효화 확인용).
    let call = |state: Arc<EngineState>| {
        let settled = fmt_date(settled);
        async move {
            let axum::Json(body) = crate::ls_overseas_chart::ls_overseas_candles(
                AxumState(state),
                AxumPath(symbol.into()),
                AxumQuery(crate::ls_overseas_chart::uc3_test_query(
                    "D",
                    &settled,
                    Some(30),
                    false,
                )),
            )
            .await
            .expect("store-backed D route");
            body
        }
    };
    let close_on = |body: &Value, date: &str| {
        body["candles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["local_date"] == date)
            .map(|c| c["close"].as_f64().unwrap())
    };
    let before = call(state.clone()).await;
    assert_eq!(close_on(&before, &wrong), Some(105.0));
    assert_eq!(close_on(&before, &missing), None);
    assert!(
        mock.seen.lock().unwrap().is_empty(),
        "include_today=0 → no live leg"
    );

    // 최초 조회 응답(API) 재사용 — 현재봉(미정산) 한 개도 섞어 보낸다.
    let mut candles: Vec<OverseasCandle> = api_days
        .iter()
        .map(|(day, close)| candle_d(day, *close))
        .collect();
    let today = fmt_date(settled + chrono::Duration::days(1));
    candles.push(candle_d(&today, 107.0));
    let report = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api_rows(candles, true)), None), now),
    )
    .await;
    let cmp = report.comparison.clone().unwrap();
    assert_eq!(cmp.counts.price_mismatch, 1, "{report:#?}");
    assert_eq!(cmp.counts.api_only, 1);
    assert_eq!(cmp.counts.store_only, 1);
    assert!(
        matches!(&report.decision, Some(Decision::Recollect { from, to, .. })
            if *from == wrong && *to == fmt_date(settled)),
        "{:?}",
        report.decision
    );
    assert_eq!(report.submit, Some(Submit::Submitted));
    let rec = &report.recollections[0];
    assert_eq!(rec.outcome, "succeeded", "{rec:#?}");
    assert_eq!(rec.lane, "background-repair/backfill");
    assert_eq!(
        rec.merged_rows, 4,
        "window {wrong}..settled, store-only day absent in API"
    );
    assert_eq!(rec.verify.mismatched, 0, "{rec:#?}");
    assert_eq!(rec.verify.matched, rec.verify.checked);
    assert_eq!(rec.verify.basis_or_source_mismatched, 0);
    assert_eq!(
        rec.verify.store_only_retained, 1,
        "store-only row kept (G4)"
    );
    assert_eq!(rec.verify.store_only_missing, 0);
    assert!(rec.verify.read_error.is_none(), "{rec:#?}");

    // 재수집은 background lane, UC 검증 예산(물리 1회 cap) 밖이다.
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["lane"], "background-repair/backfill");
    assert_eq!(seen[0]["tr"], "g3204");
    assert!(seen[0].get("max_physical_attempts").is_none());

    // 저장본: 수리 좌표는 LS·adjusted·proof 행, 저장본 전용 행은 그대로.
    let rows = read_store_window(&root, "D", symbol, &days[0], &days[24]).unwrap();
    let row = |date: &str| rows.iter().find(|b| b.trading_date == date).cloned();
    assert_eq!(row(&wrong).unwrap().close, 101.5);
    assert_eq!(row(&missing).unwrap().close, 100.0);
    assert_eq!(row(&missing).unwrap().price_basis, "adjusted");
    assert_eq!(
        row(&store_only).unwrap().close,
        100.0,
        "store-only row retained (G4)"
    );
    assert!(row(&today).is_none(), "current bar never written");
    let csv = crate::candle_csv::read(&store_path(&root, "D", symbol).unwrap()).unwrap();
    assert!(csv
        .iter()
        .all(|r| r.source == "ls" && crate::candle_csv::is_hash(&r.proof_id)));

    // journal: 비교 1행 + 재수집 1행.
    let lines = journal(&root);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    assert_eq!(lines[0]["contract"], JOURNAL_CONTRACT);
    assert_eq!(lines[0]["event"], "comparison");
    assert_eq!(lines[0]["outcome"], "compared");
    assert_eq!(lines[0]["counts"]["store_only"], 1);
    assert_eq!(lines[0]["store_only_unresolved"]["count"], 1);
    assert_eq!(lines[0]["api"]["excluded_current"], 1);
    assert_eq!(lines[0]["recollection"]["plan"]["decision"], "recollect");
    assert_eq!(lines[0]["recollection"]["intent"]["submit"], "submitted");
    assert_eq!(lines[1]["event"], "recollection");
    assert_eq!(lines[1]["comparison_id"], lines[0]["id"]);
    assert_eq!(lines[1]["report"]["outcome"], "succeeded");

    // 캐시를 거친 실제 재조회: 교정값이 보이고 저장본 전용 행도 남는다.
    let after = call(state.clone()).await;
    assert_eq!(close_on(&after, &wrong), Some(101.5));
    assert_eq!(close_on(&after, &missing), Some(100.0));
    assert_eq!(close_on(&after, &store_only), Some(100.0));

    // 같은 입력의 두 번째 관측은 journal·재수집을 반복하지 않는다(중복 억제).
    let again = observe_now(
        state.clone(),
        at(
            obs(
                symbol,
                "D",
                Some(api_rows(
                    api_days
                        .iter()
                        .map(|(day, close)| candle_d(day, *close))
                        .collect(),
                    true,
                )),
                None,
            ),
            now,
        ),
    )
    .await;
    // 교정 뒤 비교에서 남는 것은 저장본 전용 행 하나뿐 — 재수집 대상이 아니다.
    let cmp = again.comparison.clone().unwrap();
    assert_eq!(
        (
            cmp.counts.price_mismatch,
            cmp.counts.api_only,
            cmp.counts.store_only
        ),
        (0, 0, 1)
    );
    assert_eq!(again.decision, Some(Decision::NotNeeded));
    assert_eq!(mock.seen.lock().unwrap().len(), 1, "no second recollection");
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

/// 재수집 실패는 journal 에 남고 저장본을 바꾸지 않으며, 재시도 대기 동안 새 intent 를
/// 받지 않는다.
#[tokio::test]
async fn uc3_recollection_failure_is_journaled_and_cools_down() {
    let root_dir = root("daily-fail");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 6);
    let symbol = "UCFAIL";
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let before = std::fs::read(store_path(&root, "D", symbol).unwrap()).unwrap();
    let responder: Responder = Arc::new(|_request: &Value| {
        (
            200,
            json!({"rsp_cd": "99999", "rsp_msg": "synthetic failure"}),
        )
    });
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let api = |close: f64| {
        api_rows(
            days.iter()
                .map(|day| candle_d(day, if *day == days[5] { close } else { 100.0 }))
                .collect(),
            true,
        )
    };
    let report = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api(101.0)), None), now),
    )
    .await;
    let rec = &report.recollections[0];
    assert_eq!(rec.outcome, "failed");
    assert!(
        rec.error.as_deref().unwrap().starts_with("provider_error"),
        "{rec:#?}"
    );
    assert_eq!(
        std::fs::read(store_path(&root, "D", symbol).unwrap()).unwrap(),
        before
    );
    let lines = journal(&root);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["report"]["outcome"], "failed");
    // 다른 차이(새 지문)라도 재시도 대기 중이면 intent 를 받지 않는다.
    let calls = mock.seen.lock().unwrap().len();
    let second = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api(102.0)), None), now),
    )
    .await;
    assert!(
        matches!(second.submit, Some(Submit::SuppressedCooldown { .. })),
        "{second:#?}"
    );
    assert!(second.recollections.is_empty());
    assert_eq!(mock.seen.lock().unwrap().len(), calls);
    assert_eq!(journal(&root).len(), 3);
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

/// 라우트 호출점(`dispatch`)은 재수집을 기다리지 않는다. 진행 중에 들어온 같은 창의
/// 관측은 억제된다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_dispatch_does_not_block_and_suppresses_in_flight_duplicates() {
    let root_dir = root("dispatch");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 6);
    let symbol = "UCSPAWN";
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let api_days: Vec<(String, f64)> = days.iter().map(|day| (day.clone(), 100.0)).collect();
    let responder: Responder = {
        let api_days = api_days.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&api_days)))
    };
    let mock = mock(responder, Some(gate.clone())).await;
    let state = engine(&root, Some(&mock.base));
    test_hooks::set_live(&root);
    let api = |field_close: f64, field_volume: f64| {
        let mut rows: Vec<OverseasCandle> = days.iter().map(|day| candle_d(day, 100.0)).collect();
        rows[5].close = field_close;
        rows[5].volume = field_volume;
        api_rows(rows, true)
    };
    // The mock withholds every response until the gate opens below, so the
    // recollection cannot finish: dispatch must return anyway. Run it off the
    // test thread so a blocking regression fails at the 30 s hang guard
    // instead of hanging; how quickly it returned is not judged.
    let dispatched = {
        let state = state.clone();
        let observation = at(obs(symbol, "D", Some(api(101.0, 1_000.0)), None), now);
        tokio::task::spawn_blocking(move || dispatch(&state, observation))
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), dispatched)
        .await
        .expect("dispatch waited for the gated recollection")
        .unwrap();
    assert_eq!(
        gate.available_permits(),
        0,
        "returned while the response was still withheld"
    );
    // 백그라운드 재수집 요청이 모의 coordinator 에 닿을 때까지 기다린다(응답은 막혀 있다).
    for _ in 0..200 {
        if !mock.seen.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(mock.seen.lock().unwrap().len(), 1);
    assert_eq!(
        journal(&root).len(),
        1,
        "comparison journaled, recollection still running"
    );
    // 진짜 중복(같은 값) → 진행 중 intent 에 포함돼 억제.
    let duplicate = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api(101.0, 1_000.0)), None), now),
    )
    .await;
    assert_eq!(
        duplicate.submit,
        Some(Submit::SuppressedDuplicate),
        "{duplicate:#?}"
    );
    // 같은 좌표의 새 관측값(거래량 차이) → 수리 8: 버리지 않고 후속으로 합류.
    let newer = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api(100.0, 5.0)), None), now),
    )
    .await;
    assert_eq!(newer.submit, Some(Submit::MergedFollowup), "{newer:#?}");
    gate.add_permits(10);
    for _ in 0..300 {
        if journal(&root)
            .iter()
            .filter(|line| line["event"] == "recollection")
            .count()
            >= 2
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let runs: Vec<Value> = journal(&root)
        .into_iter()
        .filter(|line| line["event"] == "recollection")
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "first run + follow-up for the newer value: {runs:#?}"
    );
    assert_eq!(runs[0]["report"]["outcome"], "succeeded", "{runs:#?}");
    assert_eq!(
        mock.seen.lock().unwrap().len(),
        2,
        "the true duplicate never reached the provider; the newer value did"
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

/// 저장본 부족·변환 실패로 라우트가 API 대조 전에 반환하는 경로도 분류기에 도달한다.
/// 추가 공급자 호출은 없고, 뒤처진 저장본은 구멍 없는 창으로 재수집된다.
#[tokio::test]
async fn uc3_early_return_store_paths_reach_reconciliation() {
    let root_dir = root("early");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["UCSTALE", "UCSHALLOW", "UCMINUTE"]);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 40);
    let responder: Responder = {
        let api_days: Vec<(String, f64)> = days.iter().map(|day| (day.clone(), 100.0)).collect();
        Arc::new(move |_request: &Value| (200, g3204_payload(&api_days)))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let route = |symbol: &'static str, period: &'static str, days_arg: u32| {
        let state = state.clone();
        let settled = fmt_date(settled);
        async move {
            crate::ls_overseas_chart::ls_overseas_candles(
                AxumState(state),
                AxumPath(symbol.into()),
                AxumQuery(crate::ls_overseas_chart::uc3_test_query(
                    period,
                    &settled,
                    Some(days_arg),
                    false,
                )),
            )
            .await
        }
    };
    // (a) 변환 0행: 저장본이 요청 창(최근 10일)보다 앞에서 끝난다(F5 NFLX 형태).
    let stale: Vec<Candle> = days[..28]
        .iter()
        .map(|day| store_candle_d(day, 100.0))
        .collect();
    seed(&root, "D", "UCSTALE", &stale).await;
    assert!(
        route("UCSTALE", "D", 10).await.is_err(),
        "route keeps its explicit failure"
    );
    // (b) 범위 부족: 저장본이 최근 5거래일뿐인데 60일을 요청.
    let shallow: Vec<Candle> = days[35..]
        .iter()
        .map(|day| store_candle_d(day, 100.0))
        .collect();
    seed(&root, "D", "UCSHALLOW", &shallow).await;
    assert!(route("UCSHALLOW", "D", 60).await.is_err());
    // (c) 분봉 store miss(include_today=0, 완료 이력 없음).
    assert!(route("UCMINUTE", "1m", 1).await.is_err());
    assert!(
        mock.seen.lock().unwrap().is_empty(),
        "no provider call on the response path"
    );

    let recorded = test_hooks::take(&root);
    let reason = |symbol: &str| {
        recorded
            .iter()
            .find(|o| o.symbol == symbol)
            .and_then(|o| o.store_error.clone())
            .unwrap_or_default()
    };
    assert!(
        reason("UCSTALE").contains("proved store conversion is empty"),
        "{recorded:#?}"
    );
    assert!(
        reason("UCSHALLOW").starts_with("store_insufficient"),
        "{recorded:#?}"
    );
    assert!(
        reason("UCMINUTE").starts_with("store_insufficient"),
        "{recorded:#?}"
    );
    assert!(recorded.iter().all(|o| o.api.is_none()));

    // (a) 는 read_failed → 저장 끝 다음 거래일부터 최신 확정 거래일까지 재수집(구멍 없음).
    let stale_obs = recorded
        .iter()
        .find(|o| o.symbol == "UCSTALE")
        .unwrap()
        .clone();
    let report = observe_now(state.clone(), at(stale_obs, now)).await;
    assert_eq!(report.comparison.as_ref().unwrap().outcome, "read_failed");
    assert_eq!(
        report.comparison.as_ref().unwrap().findings[0].kind,
        Kind::ReadFailed
    );
    assert!(
        matches!(&report.decision, Some(Decision::Recollect { from, .. }) if *from == days[28]),
        "{:?}",
        report.decision
    );
    assert_eq!(report.recollections[0].outcome, "succeeded", "{report:#?}");
    assert_eq!(report.recollections[0].merged_rows, 12);
    assert_eq!(report.recollections[0].verify.matched, 12, "{report:#?}");
    assert_eq!(
        crate::us_candle_store::coverage(&root, "D", "UCSTALE")
            .unwrap()
            .1,
        fmt_date(settled)
    );
    let rows = read_store_window(&root, "D", "UCSTALE", &days[0], &days[39]).unwrap();
    assert_eq!(
        rows.len(),
        40,
        "contiguous — no hole between old tail and repair"
    );
    assert!(
        route("UCSTALE", "D", 10).await.is_ok(),
        "re-query now served from the store"
    );
    // (b) 꼬리가 최신이면 재수집하지 않는다(깊이 부족은 기존 E1 백필 소유).
    let shallow_obs = recorded
        .iter()
        .find(|o| o.symbol == "UCSHALLOW")
        .unwrap()
        .clone();
    let report = observe_now(state.clone(), at(shallow_obs, now)).await;
    assert_eq!(report.comparison.as_ref().unwrap().outcome, "read_failed");
    assert_eq!(report.decision, Some(Decision::DeferredTailFresh));
    // (c) 저장 파일이 없으면 부분 저장본을 새로 만들지 않는다.
    let minute_obs = recorded
        .iter()
        .find(|o| o.symbol == "UCMINUTE")
        .unwrap()
        .clone();
    let report = observe_now(state.clone(), at(minute_obs, now)).await;
    assert_eq!(
        report.decision,
        Some(Decision::DeferredNoStore),
        "{report:#?}"
    );
    assert!(store_path(&root, "1m", "UCMINUTE").is_some_and(|p| !p.exists()));
    assert_eq!(
        mock.seen.lock().unwrap().len(),
        1,
        "only the (a) recollection"
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

/// 분봉 재수집: 거래일 창(전날 밤 주간거래 포함)만 쓰고 현재 거래일 봉은 쓰지 않는다.
#[tokio::test]
async fn uc3_minute_recollection_writes_trading_date_window_only() {
    let root_dir = root("minute");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = chrono::Utc::now().timestamp();
    let settled = calendar.latest_settled(now).unwrap();
    let days = trading_days(&calendar, settled, 3);
    let (d0, d1, d2) = (days[0].clone(), days[1].clone(), days[2].clone());
    // 거래일 day 의 주간거래는 전날(달력일) 현지 20:00 부터다(월요일이면 일요일 밤).
    let prev_local = |day: &str| fmt_date(parse_date(day).unwrap().pred_opt().unwrap());
    let symbol = "UCMIN";
    // 저장본: d0, d1 정규장 봉. d2 는 비어 있다(뒤처짐).
    let stored: Vec<Candle> = [&d0, &d1]
        .iter()
        .map(|day| {
            let c = candle_m(day, "1000", 50.0);
            Candle::new(c.ts, c.open, c.high, c.low, c.close, c.volume)
        })
        .collect();
    seed(&root, "1m", symbol, &stored).await;
    // API(재수집 응답): d1 정규장 교정값, d2 주간거래(전날 밤)·정규장, 현재 거래일 봉.
    let current_local = fmt_date(settled);
    let provider = vec![
        candle_m(&d1, "1000", 51.0),
        candle_m(&prev_local(&d2), "2030", 52.0),
        candle_m(&d2, "1000", 53.0),
        candle_m(&current_local, "2030", 99.0), // 다음 거래일(현재) — 미정산
    ];
    let responder: Responder = {
        let provider = provider.clone();
        Arc::new(move |_request: &Value| (200, g3203_payload(&provider)))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let mut api = ApiRows {
        tr: "g3203".into(),
        candles: provider.clone(),
        end_signal: true,
        ..Default::default()
    };
    api.candles.insert(0, candle_m(&d0, "1000", 50.0));
    let report = observe_now(state.clone(), obs(symbol, "1m", Some(api), None)).await;
    let cmp = report.comparison.clone().unwrap();
    assert_eq!(cmp.counts.matched, 1, "{report:#?}");
    assert_eq!(cmp.counts.price_mismatch, 1);
    assert_eq!(cmp.counts.api_only, 2);
    assert!(
        matches!(&report.decision, Some(Decision::Recollect { from, to, trading_days: 2, .. })
            if *from == d1 && *to == d2),
        "{:?}",
        report.decision
    );
    let rec = &report.recollections[0];
    assert_eq!(rec.outcome, "succeeded", "{rec:#?}");
    assert_eq!(rec.merged_rows, 3);
    assert_eq!(
        rec.excluded_current, 1,
        "current trading date row not merged"
    );
    assert_eq!(rec.verify.mismatched, 0, "{rec:#?}");
    assert_eq!(rec.verify.matched, 3);
    assert!(rec.verify.read_error.is_none(), "{rec:#?}");
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen[0]["tr"], "g3203");
    assert_eq!(seen[0]["lane"], "background-repair/backfill");
    let rows = read_store_window(
        &root,
        "1m",
        symbol,
        &d0,
        &fmt_date(settled + chrono::Duration::days(3)),
    )
    .unwrap();
    let closes: Vec<(String, f64)> = rows
        .iter()
        .map(|b| (b.trading_date.clone(), b.close))
        .collect();
    assert_eq!(
        closes,
        vec![
            (d0.clone(), 50.0),
            (d1.clone(), 51.0),
            (d2.clone(), 52.0),
            (d2.clone(), 53.0)
        ],
        "daytime row filed under its trading date; current bar never written"
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

// --- 수리 1 (Astra UC3-F01/F02/F03) ------------------------------------------------

/// D 저장본 6거래일 + 모의 coordinator. `fail_first` 번째 호출까지는 공급자 오류로 답한다.
async fn repair_fixture(
    tag: &str,
    symbol: &str,
    fail_first: usize,
    provider_days: Option<Vec<(String, f64)>>,
) -> (
    crate::test_temp::TestTempDir,
    String,
    Arc<EngineState>,
    Mock,
    Vec<String>,
) {
    let root_dir = root(tag);
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    std::mem::forget(owner);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 6);
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider = provider_days.unwrap_or_else(|| {
        days.iter()
            .map(|day| (day.clone(), if *day == days[5] { 101.0 } else { 100.0 }))
            .collect()
    });
    let responder: Responder = Arc::new(move |_request: &Value| {
        if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < fail_first {
            (
                200,
                json!({"rsp_cd": "99999", "rsp_msg": "synthetic failure"}),
            )
        } else {
            (200, g3204_payload(&provider))
        }
    });
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    (root_dir, root, state, mock, days)
}

fn daily_api(days: &[String], close_last: f64) -> ApiRows {
    api_rows(
        days.iter()
            .map(|day| candle_d(day, if *day == days[5] { close_last } else { 100.0 }))
            .collect(),
        true,
    )
}

fn at(mut obs: Observation, now: i64) -> Observation {
    obs.now = now;
    obs
}

/// F01: 실패 뒤 CSV·API 가 그대로여도 재시도 대기가 끝나면 같은 관측이 다시 제출된다.
#[tokio::test]
async fn uc3_failed_recollection_is_retried_after_cooldown_with_same_input() {
    let (_root_dir, root, state, mock, days) =
        repair_fixture("retry-same", "UCRETRY", 1, None).await;
    let t0 = daily_gap_now();
    let first = observe_now(
        state.clone(),
        at(obs("UCRETRY", "D", Some(daily_api(&days, 101.0)), None), t0),
    )
    .await;
    assert_eq!(first.recollections[0].outcome, "failed", "{first:#?}");
    // 재시도 대기 중 같은 입력: 저장본을 다시 읽지도, 공급자를 부르지도 않는다.
    let cooling = observe_now(
        state.clone(),
        at(
            obs("UCRETRY", "D", Some(daily_api(&days, 101.0)), None),
            t0 + 10,
        ),
    )
    .await;
    assert!(
        matches!(cooling.submit, Some(Submit::SuppressedCooldown { .. })),
        "{cooling:#?}"
    );
    assert_eq!(mock.seen.lock().unwrap().len(), 1);
    // 기한 뒤 같은 입력 → 다시 제출되고 이번에는 교정된다.
    let retried = observe_now(
        state.clone(),
        at(
            obs("UCRETRY", "D", Some(daily_api(&days, 101.0)), None),
            t0 + cooldown_secs() + 120,
        ),
    )
    .await;
    assert_eq!(retried.submit, Some(Submit::Submitted), "{retried:#?}");
    assert_eq!(
        retried.recollections[0].outcome, "succeeded",
        "{retried:#?}"
    );
    assert_eq!(mock.seen.lock().unwrap().len(), 2);
    let lines = journal(&root);
    assert_eq!(
        lines
            .iter()
            .filter(|l| l["event"] == "recollection")
            .map(|l| l["report"]["outcome"].as_str().unwrap().to_string())
            .collect::<Vec<_>>(),
        vec!["failed", "succeeded"]
    );
    mock.server.abort();
}

/// F01: 재시도 대기 중에 들어온 새 관측은 journal 에 남고, 기한 뒤 같은 관측이 제출된다.
#[tokio::test]
async fn uc3_observation_suppressed_during_cooldown_is_retried_after_expiry() {
    let (_root_dir, root, state, mock, days) =
        repair_fixture("retry-cooling", "UCCOOL", 1, None).await;
    let t0 = daily_gap_now();
    let first = observe_now(
        state.clone(),
        at(obs("UCCOOL", "D", Some(daily_api(&days, 101.0)), None), t0),
    )
    .await;
    assert_eq!(first.recollections[0].outcome, "failed");
    let during = observe_now(
        state.clone(),
        at(
            obs("UCCOOL", "D", Some(daily_api(&days, 102.0)), None),
            t0 + 30,
        ),
    )
    .await;
    assert!(
        matches!(during.submit, Some(Submit::SuppressedCooldown { .. })),
        "{during:#?}"
    );
    assert_eq!(journal(&root).len(), 3, "new observation is journaled once");
    let after = observe_now(
        state.clone(),
        at(
            obs("UCCOOL", "D", Some(daily_api(&days, 102.0)), None),
            t0 + cooldown_secs() + 120,
        ),
    )
    .await;
    assert_eq!(after.submit, Some(Submit::Submitted), "{after:#?}");
    assert_eq!(after.recollections.len(), 1);
    assert_eq!(mock.seen.lock().unwrap().len(), 2);
    mock.server.abort();
}

/// F02: 최초 API 전용 좌표가 재수집 응답에서 빠지면 성공이 아니라 미해결이다.
#[tokio::test]
async fn uc3_obligation_missing_from_recollection_response_is_unresolved() {
    let root_dir = root("obligation-missing");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 6);
    let symbol = "UCMISS";
    // 저장본에는 days[4] 가 없다(API 전용), days[5] 는 가격 차이.
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .filter(|day| **day != days[4])
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    // 재수집 응답은 종료 신호와 함께 days[5] 만 준다 — days[4] 가 빠졌다.
    let provider = vec![(days[5].clone(), 101.0)];
    let responder: Responder = Arc::new(move |_request: &Value| (200, g3204_payload(&provider)));
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let report = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(daily_api(&days, 101.0)), None), now),
    )
    .await;
    let cmp = report.comparison.clone().unwrap();
    assert_eq!((cmp.counts.api_only, cmp.counts.price_mismatch), (1, 1));
    let rec = &report.recollections[0];
    assert_eq!(rec.outcome, "unresolved", "{rec:#?}");
    assert_eq!(rec.verify.obligations, 2);
    assert_eq!(rec.verify.obligations_resolved, 1);
    assert!(rec
        .verify
        .unresolved
        .iter()
        .any(|u| u.trading_date == days[4] && u.reason == "missing_from_response"));
    let lines = journal(&root);
    let recollection = lines.iter().find(|l| l["event"] == "recollection").unwrap();
    assert_eq!(recollection["report"]["outcome"], "unresolved");
    assert_eq!(
        recollection["report"]["verify"]["unresolved"][0]["reason"],
        "missing_from_response"
    );
    // 미해결이면 같은 입력은 조치가 남은 상태로 유지된다(재시도 대기 뒤 재제출 가능).
    assert!(
        memo_get(&format!("pre|{}", intent_key(symbol, "D"))).is_some_and(|(_, pending)| pending)
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

/// F02: 병합 뒤 proven 재조회가 실패하면 성공으로 기록하지 않는다.
#[tokio::test]
async fn uc3_reader_failure_after_merge_is_not_success() {
    let (_root_dir, root, state, mock, days) =
        repair_fixture("reader-fail", "UCREAD", 0, None).await;
    test_hooks::force_reader_error(&root, true);
    let report = observe_now(
        state.clone(),
        at(
            obs("UCREAD", "D", Some(daily_api(&days, 101.0)), None),
            daily_gap_now(),
        ),
    )
    .await;
    test_hooks::force_reader_error(&root, false);
    let rec = &report.recollections[0];
    assert!(rec.merged_rows > 0);
    assert_eq!(rec.outcome, "unresolved", "{rec:#?}");
    assert!(rec.verify.read_error.is_some());
    assert!(rec
        .verify
        .unresolved
        .iter()
        .any(|u| u.trading_date == days[5] && u.reason == "reader_error"));
    mock.server.abort();
}

// --- 수리 2 (Astra UC3R2-F01/F02/F03) ----------------------------------------------

/// W 저장본(09-04·09-11·09-18) + 공급자 응답을 바꿀 수 있는 모의 coordinator.
async fn weekly_fixture(
    tag: &str,
    symbol: &str,
) -> (
    crate::test_temp::TestTempDir,
    String,
    Arc<EngineState>,
    Mock,
    Arc<Mutex<Vec<(String, f64)>>>,
) {
    let root_dir = root(tag);
    let root = root_dir.as_str().to_owned();
    std::mem::forget(crate::series_ledger_store::test_owner(&root));
    seed(
        &root,
        "W",
        symbol,
        &["20260904", "20260911", "20260918"]
            .iter()
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let provider = Arc::new(Mutex::new(Vec::<(String, f64)>::new()));
    let responder: Responder = {
        let provider = provider.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&provider.lock().unwrap())))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    (root_dir, root, state, mock, provider)
}

fn weekly_api(rows: &[(&str, f64)]) -> ApiRows {
    api_rows(rows.iter().map(|(d, c)| candle_d(d, *c)).collect(), true)
}

fn recollections(root: &str) -> Vec<Value> {
    journal(root)
        .into_iter()
        .filter(|line| line["event"] == "recollection")
        .collect()
}

/// UC3R2-F03: 교정 전에 저장본을 읽은 조회가 교정 뒤에 끝나도 코어 캐시에 게시되지 않는다.
/// 실제 라우트를 게시 직전에 멈추고 그 사이 background 교정을 끝낸 뒤 풀어, 다시 조회한
/// 값이 원장·proof·캐시를 거친 교정값인지 본다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_late_pre_correction_query_is_not_published_after_correction() {
    let root_dir = root("late-publish");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let days = trading_days(&calendar, settled, 25);
    let symbol = "UCLATE";
    let wrong = days[23].clone();
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .map(|day| store_candle_d(day, if *day == wrong { 105.0 } else { 100.0 }))
            .collect::<Vec<_>>(),
    )
    .await;
    let api_days: Vec<(String, f64)> = days[18..]
        .iter()
        .map(|day| (day.clone(), if *day == wrong { 101.5 } else { 100.0 }))
        .collect();
    let responder: Responder = {
        let api_days = api_days.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&api_days)))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let route = |state: Arc<EngineState>| {
        let settled = fmt_date(settled);
        async move {
            let axum::Json(body) = crate::ls_overseas_chart::ls_overseas_candles(
                AxumState(state),
                AxumPath(symbol.into()),
                AxumQuery(crate::ls_overseas_chart::uc3_test_query(
                    "D",
                    &settled,
                    Some(30),
                    false,
                )),
            )
            .await
            .expect("store-backed D route");
            body
        }
    };
    let close_on = |body: &Value, date: &str| {
        body["candles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["local_date"] == date)
            .map(|c| c["close"].as_f64().unwrap())
    };
    // 조회 A: 교정 전 저장본을 읽고 캐시 게시 직전에 멈춘다.
    let pause = test_hooks::arm_publish_pause(&root);
    let mut late = tokio::spawn(route(state.clone()));
    wait_for_pause(&pause.0, &mut late).await;
    // 그 사이 background 교정이 끝난다(병합 + 캐시 무효화).
    let report = observe_now(
        state.clone(),
        at(
            obs(
                symbol,
                "D",
                Some(api_rows(
                    api_days.iter().map(|(d, c)| candle_d(d, *c)).collect(),
                    true,
                )),
                None,
            ),
            now,
        ),
    )
    .await;
    assert_eq!(report.recollections[0].outcome, "succeeded", "{report:#?}");
    // 조회 A 를 풀어 준다 — A 자신의 응답은 교정 전 값일 수 있다.
    pause.1.add_permits(1);
    let late_body = join_after_pause(late).await;
    assert_eq!(close_on(&late_body, &wrong), Some(105.0));
    // 다음 조회는 교정값이어야 한다(A 가 교정 전 값을 fresh 로 게시하지 않았다).
    let after = route(state.clone()).await;
    assert_eq!(close_on(&after, &wrong), Some(101.5));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

// --- 수리 3 (Astra UC3R3-F01) -------------------------------------------------------

/// UC3R3-F01: 후속 창도 `plan` 과 같은 거래일 상한 안에서만 넓힌다. 상한 밖 미해결 의무는
/// 창에 넣지 않고 `beyond_cap` 으로 돌려준다.
#[test]
fn uc3_followup_window_respects_trading_day_cap() {
    // 기존 창 테스트와 같은 3거래일 상한(09-21 휴장): 허용 창 20260918~20260923.
    let calendar = TradingCalendar::with_closed([d("20260921")]);
    let floor = fmt_date(cap_floor(&calendar, d("20260923"), 3));
    assert_eq!(floor, "20260918");
    let key = intent_key("UCCAP", "D");
    let ob = |date: &str| Obligation {
        key: date.parse().unwrap(),
        trading_date: date.into(),
        kind: Kind::PriceMismatch,
        fingerprint: String::new(),
    };
    let w = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        submit(
            &key,
            w("20260918", "20260923"),
            &[ob("20260918")],
            &floor,
            10
        ),
        Submit::Submitted
    );
    assert_eq!(
        submit(
            &key,
            w("20260922", "20260923"),
            &[ob("20260922")],
            &floor,
            10
        ),
        Submit::MergedFollowup
    );
    // 첫 시도가 상한 밖 20260916 을 미해결로 돌려줘도 후속 창은 하한을 넘지 않는다.
    let follow = finish(&key, 10, vec![ob("20260916"), ob("20260918")]).unwrap();
    assert_eq!(follow.window, w("20260918", "20260923"));
    assert_eq!(
        follow
            .obligations
            .iter()
            .map(|o| o.trading_date.as_str())
            .collect::<Vec<_>>(),
        vec!["20260918", "20260922"]
    );
    assert_eq!(follow.beyond_cap, vec![ob("20260916")]);
    // 관측 단계에서도 상한 밖 의무는 재수집 의무에서 빠진다.
    let (inside, beyond) = split_by_floor(vec![ob("20260916"), ob("20260922")], "20260918");
    assert_eq!(inside, vec![ob("20260922")]);
    assert_eq!(beyond, vec![ob("20260916")]);
}

/// UC3R3-F01: D 경로 — 상한 안팎 차이가 함께 있고 재수집 중 새 좌표가 합류해도 공급자
/// 요청·저장 범위는 상한 안에 머물고, 상한 밖 좌표는 저장본 그대로·명시적 미해결로 남는다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_daily_followup_stays_inside_cap_and_keeps_beyond_cap_unresolved() {
    let root_dir = root("cap-daily");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let calendar = TradingCalendar::load(&root);
    let now = daily_gap_now();
    let settled = daily_settled(&calendar, now);
    let cap = daily_cap_days() as usize;
    let days = trading_days(&calendar, settled, cap + 10);
    let floor = fmt_date(cap_floor(&calendar, settled, cap as u32));
    let symbol = "UCCAPD";
    seed(
        &root,
        "D",
        symbol,
        &days
            .iter()
            .map(|day| store_candle_d(day, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let beyond_day = days[2].clone(); // 상한 밖
    let inside_day = days[cap + 5].clone(); // 상한 안
    let joined_day = days[cap + 8].clone(); // 재수집 중 합류
    assert!(beyond_day < floor && inside_day >= floor);
    let value = |day: &String, joined: bool| {
        if *day == beyond_day || *day == inside_day || (joined && *day == joined_day) {
            101.0
        } else {
            100.0
        }
    };
    let provider: Vec<(String, f64)> = days.iter().map(|d| (d.clone(), value(d, true))).collect();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let responder: Responder = {
        let provider = provider.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&provider)))
    };
    let mock = mock(responder, Some(gate.clone())).await;
    let state = engine(&root, Some(&mock.base));
    test_hooks::set_live(&root);
    let api = |joined: bool| {
        api_rows(
            days.iter().map(|d| candle_d(d, value(d, joined))).collect(),
            true,
        )
    };
    dispatch(&state, at(obs(symbol, "D", Some(api(false)), None), now));
    for _ in 0..200 {
        if !mock.seen.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // 재수집 중 새 좌표 합류.
    let merged = observe_now(
        state.clone(),
        at(obs(symbol, "D", Some(api(true)), None), now),
    )
    .await;
    assert_eq!(merged.submit, Some(Submit::MergedFollowup), "{merged:#?}");
    gate.add_permits(10);
    for _ in 0..300 {
        if journal(&root)
            .iter()
            .filter(|l| l["event"] == "recollection")
            .count()
            >= 2
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "first run + follow-up");
    // 요청 하한: fetch_bounds 는 from 3일 전을 sdate 로 둔다 — from 은 상한 하한 이상.
    let floor_sdate = us_session::shift_yyyymmdd(&floor, -3);
    for request in &seen {
        let sdate = request["body"]["g3204InBlock"]["sdate"].as_str().unwrap();
        assert!(
            sdate >= floor_sdate.as_str(),
            "sdate {sdate} < {floor_sdate}"
        );
    }
    let runs: Vec<Value> = journal(&root)
        .into_iter()
        .filter(|l| l["event"] == "recollection")
        .collect();
    for run in &runs {
        assert!(
            run["window"]["from"].as_str().unwrap() >= floor.as_str(),
            "{run}"
        );
        assert_eq!(run["report"]["outcome"], "succeeded", "{run}");
    }
    // 상한 밖 좌표: 저장본 그대로, comparison journal 에 명시적 미해결로 남음.
    let rows = read_store_window(&root, "D", symbol, &days[0], &days[days.len() - 1]).unwrap();
    let close = |day: &String| rows.iter().find(|b| b.trading_date == *day).unwrap().close;
    assert_eq!(close(&beyond_day), 100.0);
    assert_eq!(close(&inside_day), 101.0);
    assert_eq!(close(&joined_day), 101.0);
    let comparison = journal(&root)
        .into_iter()
        .find(|l| l["event"] == "comparison")
        .unwrap();
    assert_eq!(
        comparison["recollection"]["beyond_cap_obligations"][0]["trading_date"],
        beyond_day.as_str()
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

// --- 수리 7 (구조 단순화: 종목·주기당 활성 주말 큐 항목 하나) ---------------------------

const WED: &str = "120000";

fn wed() -> i64 {
    us_session::local_yyyymmdd_hhmmss_to_epoch("20260923", WED)
}
fn fri_window() -> i64 {
    us_session::local_yyyymmdd_hhmmss_to_epoch("20260925", "201000")
}
fn fri() -> i64 {
    us_session::local_yyyymmdd_hhmmss_to_epoch("20260925", "210000")
}

fn wkey(symbol: &str) -> crate::weekend_period_queue::PeriodQueueKey {
    weekend_key("82", symbol, "W")
}

fn witem(root: &str, symbol: &str) -> (crate::weekend_period_queue::PeriodQueueItem, WeekendState) {
    let item = crate::weekend_period_queue::item_copy(root, &wkey(symbol))
        .unwrap()
        .expect("uc3 weekend item");
    let state = WeekendState::parse(&item.eligibility_snapshot).expect("schema 2 snapshot");
    (item, state)
}

fn dates(state: &WeekendState) -> Vec<String> {
    state
        .obligations
        .iter()
        .map(|o| o.trading_date.clone())
        .collect()
}

fn wobs(symbol: &str, rows: &[(&str, f64)], now: i64) -> Observation {
    let mut full = vec![("20260828", 100.0)]; // 가장 이른 버킷(부분 가능) — 비교에서 빠짐
    full.extend_from_slice(rows);
    at(obs(symbol, "W", Some(weekly_api(&full)), None), now)
}

fn set_provider(provider: &Arc<Mutex<Vec<(String, f64)>>>, rows: &[(&str, f64)]) {
    *provider.lock().unwrap() = rows.iter().map(|(d, c)| (d.to_string(), *c)).collect();
}

fn state_of(root: &str, symbol: &str) -> crate::weekend_period_queue::PeriodQueueState {
    witem(root, symbol).0.state
}

use crate::weekend_period_queue::PeriodQueueState as QS;

/// 병합 규칙(순수): 창 합집합·하한 적용, 하한 밖 의무 제거, 내용이 바뀔 때만 revision 증가.
#[test]
fn uc3_weekend_state_merge_respects_floor_and_revision() {
    let ob = |date: &str| Obligation {
        key: date.parse().unwrap(),
        trading_date: date.into(),
        kind: Kind::PriceMismatch,
        fingerprint: String::new(),
    };
    let base = WeekendState {
        schema: WEEKEND_SCHEMA,
        exchcd: "82".into(),
        from: "20260911".into(),
        to: "20260922".into(),
        floor: "20260701".into(),
        obligations: vec![ob("20260911")],
        store_only: vec![],
        revision: 0,
        comparison_id: "a".into(),
    };
    let first = merge_weekend_state(None, &base);
    assert_eq!(first.revision, 1);
    assert_eq!(
        merge_weekend_state(Some(&first), &base),
        first,
        "idempotent"
    );
    let later = WeekendState {
        from: "20260601".into(),
        to: "20260925".into(),
        floor: "20260710".into(),
        obligations: vec![ob("20260605"), ob("20260918")],
        comparison_id: "b".into(),
        ..base.clone()
    };
    let merged = merge_weekend_state(Some(&first), &later);
    assert_eq!(merged.floor, "20260710", "latest floor");
    assert_eq!(
        merged.from, "20260710",
        "window never widened below the floor"
    );
    assert_eq!(merged.to, "20260925");
    assert_eq!(
        dates(&merged),
        vec!["20260911", "20260918"],
        "beyond-floor obligation dropped"
    );
    assert_eq!(merged.revision, 2);
    assert_eq!(merged.comparison_id, "b");
}

/// 창 밖 관측은 활성 항목 하나로 큐에 들어가고(공급자 호출 없음), 서명된 창 안에서만
/// `execution_window` 를 실어 재수집·재조회 검증 뒤 완료된다. 창 없는 W 전송은 거부된다.
#[tokio::test]
async fn uc3_wmy_difference_is_recollected_on_weekday_without_window() {
    let symbol = "UCW7A";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-basic", symbol).await;
    let report = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    assert_eq!(report.submit, Some(Submit::Submitted), "{report:#?}");
    assert_eq!(
        report.weekend.as_ref().unwrap()["state"],
        "queued"
    );
    let (item, st) = witem(&root, symbol);
    assert_eq!(item.state, QS::Queued);
    assert_eq!(
        item.key.bucket_id, "uc3-reconcile",
        "no date window / generation in identity"
    );
    assert_eq!((st.from.as_str(), st.to.as_str()), ("20260911", "20260922"));
    assert_eq!(dates(&st), vec!["20260911"]);
    assert!(mock.seen.lock().unwrap().is_empty());
    let lines = journal(&root);
    assert_eq!(
        lines[0]["recollection"]["weekend"]["state"],
        "queued"
    );
    crate::candle_store::collection_gate::control(&root,"drain").unwrap();
    assert!(matches!(weekend_tick(&state,&wkey(symbol),wed()+30).await,WeekendTick::Wait(_)));
    assert!(mock.seen.lock().unwrap().is_empty());
    assert_eq!(witem(&root,symbol).0.attempts,0);
    crate::candle_store::collection_gate::control(&root,"resume").unwrap();
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), wed()+60).await,
        WeekendTick::Done
    );
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["lane"], "background-repair/backfill");
    assert!(seen[0]["execution_window"].is_null());
    assert_eq!(state_of(&root, symbol), QS::Completed);
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260918").unwrap();
    assert_eq!(
        rows.iter()
            .find(|b| b.trading_date == "20260911")
            .unwrap()
            .close,
        101.0
    );
    let run = recollections(&root).pop().unwrap();
    assert_eq!(run["report"]["outcome"], "succeeded");
    assert!(run["report"]["execution_window"].is_null());
    mock.server.abort();
}

/// 같은 종목·주기의 새 관측은 활성 항목 하나에 병합된다(항목이 늘지 않음). 같은 관측은
/// 바뀌는 것이 없다.
#[tokio::test]
async fn uc3_wmy_single_active_item_merges_observations() {
    let symbol = "UCW7B";
    let (_root_dir, root, state, mock, _provider) = weekly_fixture("w7-merge", symbol).await;
    let first = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    assert_eq!(first.submit, Some(Submit::Submitted));
    let merged = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 102.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed() + 60,
        ),
    )
    .await;
    assert_eq!(merged.submit, Some(Submit::MergedFollowup), "{merged:#?}");
    let items =
        crate::weekend_period_queue::queued_items_from_source(&root, "uc3_reconcile").unwrap();
    assert_eq!(items.len(), 1, "one active item per symbol/period");
    let (_, st) = witem(&root, symbol);
    assert_eq!(dates(&st), vec!["20260904", "20260911"]);
    assert_eq!(st.from, "20260904");
    assert_eq!(st.revision, 2);
    let again = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 102.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed() + 120,
        ),
    )
    .await;
    assert!(
        again.deduplicated || again.submit == Some(Submit::SuppressedDuplicate),
        "{again:#?}"
    );
    assert_eq!(witem(&root, symbol).1.revision, 2);
    mock.server.abort();
}

/// 실행 중 합류: 재수집이 끝나고 판정 전에 들어온 새 의무는 같은 항목에 남고, 판정은 그
/// 항목을 다시 Queued 로 되돌린다. 다음 박자에 실행되어 완료된다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_wmy_merge_during_run_requeues_same_item() {
    let symbol = "UCW7C";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-running", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    let pause = test_hooks::arm_finalize_pause(&root);
    let mut tick = {
        let state = state.clone();
        tokio::spawn(async move { weekend_tick(&state, &wkey(symbol), fri()).await })
    };
    wait_for_pause(&pause.0, &mut tick).await;
    // 실행이 끝났지만 판정 전 — 09-18 차이가 합류한다.
    let joined = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 103.0),
            ],
            wed() + 90,
        ),
    )
    .await;
    assert_eq!(joined.submit, Some(Submit::MergedFollowup), "{joined:#?}");
    pause.1.add_permits(1);
    assert_eq!(join_after_pause(tick).await, WeekendTick::Next);
    let (item, st) = witem(&root, symbol);
    assert_eq!(item.state, QS::Queued, "same item re-queued");
    assert_eq!(item.attempts, 0);
    assert_eq!(
        dates(&st),
        vec!["20260918"],
        "only the merged obligation remains"
    );
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 103.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri() + 60).await,
        WeekendTick::Done
    );
    assert_eq!(state_of(&root, symbol), QS::Completed);
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260918").unwrap();
    let close = |f: &str| rows.iter().find(|b| b.trading_date == f).unwrap().close;
    assert_eq!((close("20260911"), close("20260918")), (101.0, 103.0));
    assert_eq!(mock.seen.lock().unwrap().len(), 2);
    mock.server.abort();
}

/// 동시 합류: 한 관측이 큐 병합 직전에 멈춘 사이 다른 관측이 병합해도(순서 결정적 재현)
/// 두 의무가 모두 남는다(큐 잠금 안의 단일 읽기·병합·쓰기). 재기동 뒤에도 그대로다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_wmy_concurrent_observations_merge_atomically() {
    let symbol = "UCW7D";
    let (_root_dir, root, state, mock, _provider) = weekly_fixture("w7-race", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    let pause = test_hooks::arm_upsert_pause(&root);
    let mut slow = {
        let state = state.clone();
        tokio::spawn(async move {
            observe_now(
                state,
                wobs(
                    symbol,
                    &[
                        ("20260904", 102.0),
                        ("20260911", 101.0),
                        ("20260918", 100.0),
                    ],
                    wed() + 60,
                ),
            )
            .await
        })
    };
    wait_for_pause(&pause.0, &mut slow).await;
    let fast = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 103.0),
            ],
            wed() + 90,
        ),
    )
    .await;
    assert_eq!(fast.submit, Some(Submit::MergedFollowup));
    pause.1.add_permits(1);
    let slow = join_after_pause(slow).await;
    assert_eq!(slow.submit, Some(Submit::MergedFollowup), "{slow:#?}");
    let (_, st) = witem(&root, symbol);
    assert_eq!(
        dates(&st),
        vec!["20260904", "20260911", "20260918"],
        "{st:#?}"
    );
    // 재기동: 메모리 상태 없이 큐만으로 활성 항목 하나를 잇는다.
    assert_eq!(resume_weekend_intents(&state), 1);
    assert_eq!(
        dates(&witem(&root, symbol).1),
        vec!["20260904", "20260911", "20260918"]
    );
    mock.server.abort();
}

/// 재기동: 활성 항목 하나만 보고 이어 간다. 여러 번 재기동해도 항목이 늘지 않으며, 보존된
/// 의무 전부로 실행·완료된다.
#[tokio::test]
async fn uc3_wmy_restart_resumes_single_active_item() {
    let symbol = "UCW7E";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-restart", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 102.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed() + 60,
        ),
    )
    .await;
    for _ in 0..3 {
        assert_eq!(resume_weekend_intents(&state),1);
    }
    assert!(mock.seen.lock().unwrap().is_empty());
    assert_eq!(
        crate::weekend_period_queue::queued_items_from_source(&root, "uc3_reconcile")
            .unwrap()
            .len(),
        1
    );
    set_provider(
        &provider,
        &[
            ("20260904", 102.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri()).await,
        WeekendTick::Done
    );
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260918").unwrap();
    let close = |f: &str| rows.iter().find(|b| b.trading_date == f).unwrap().close;
    assert_eq!((close("20260904"), close("20260911")), (102.0, 101.0));
    mock.server.abort();
}

fn legacy_item(root: &str, symbol: &str, bucket: &str, snapshot: &str, now: i64) {
    let state=WeekendState {schema:WEEKEND_SCHEMA,exchcd:"82".into(),from:"20260911".into(),
        to:"20260922".into(),floor:"20260601".into(),obligations:vec![],store_only:vec![],revision:0,comparison_id:"legacy".into()};
    let mut item=weekend_template(&legacy_key(symbol,bucket),&state,now);
    item.eligibility_snapshot=snapshot.into();
    crate::weekend_period_queue::WeekendPeriodQueue::open(root).unwrap().enqueue(item).unwrap();
}

fn legacy_key(symbol: &str, bucket: &str) -> crate::weekend_period_queue::PeriodQueueKey {
    crate::weekend_period_queue::PeriodQueueKey {
        market: "us".into(),
        venue: "uc3:82".into(),
        symbol: symbol.into(),
        period: "W".into(),
        bucket_id: bucket.into(),
    }
}

/// 과거 세대 형식(`uc3-reconcile:{from}-{to}:{세대}`) 항목 여러 개는 재기동 때 단일 활성
/// 항목으로 병합 이관되고(합류분 포함), 원래 항목은 이관 사유로 격리된다. 읽을 수 없는
/// 항목은 격리된다.
#[tokio::test]
async fn uc3_wmy_legacy_generation_items_are_migrated() {
    let root_dir = root("w7-legacy");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = engine(&root, Some("http://127.0.0.1:1"));
    let symbol = "UCW7F";
    let ob = |date: &str| {
        json!({"key": daily_key(us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""), "W").unwrap(),
               "trading_date": date, "kind": "price_mismatch"})
    };
    let gen_a = "uc3-reconcile:20260911-20260922:aaaaaaaaaaaaaaaa";
    let gen_b = "uc3-reconcile:20260911-20260922:bbbbbbbbbbbbbbbb";
    let bad = "uc3-reconcile:20260911-20260922:cccccccccccccccc";
    legacy_item(
        &root,
        symbol,
        gen_a,
        &json!({"comparison_id": "a", "obligations": [ob("20260911")], "store_only": [],
                "floor": "20260601",
                "followup": {"from": "20260904", "to": "20260922", "obligations": [ob("20260904")]}})
        .to_string(),
        wed() - 200,
    );
    legacy_item(
        &root,
        symbol,
        gen_b,
        &json!({"comparison_id": "b", "obligations": [ob("20260918")], "store_only": [], "floor": "20260601"})
            .to_string(),
        wed() - 200,
    );
    legacy_item(&root, "UCW7BAD", bad, "not-json", wed() - 200);
    assert_eq!(resume_weekend_intents(&state), 1);
    for (sym, bucket) in [(symbol, gen_a), (symbol, gen_b), ("UCW7BAD", bad)] {
        let item = crate::weekend_period_queue::item_copy(&root, &legacy_key(sym, bucket))
            .unwrap()
            .unwrap();
        assert_eq!(item.state, QS::Isolated, "{bucket}");
    }
    let (item, st) = witem(&root, symbol);
    assert_eq!(item.state, QS::Queued);
    assert_eq!(dates(&st), vec!["20260904", "20260911", "20260918"]);
    assert_eq!((st.from.as_str(), st.to.as_str()), ("20260904", "20260922"));
    let isolated: Vec<Value> = journal(&root)
        .into_iter()
        .filter(|l| l["event"] == "weekend_isolated")
        .collect();
    assert_eq!(
        isolated
            .iter()
            .filter(|l| l["reason"] == "uc3_reconcile_migrated_to_single_item")
            .count(),
        2
    );
    assert!(isolated
        .iter()
        .any(|l| l["reason"] == "uc3_reconcile_unreadable_snapshot"));
    // 다시 재기동해도 이관이 반복되지 않는다.
    assert_eq!(resume_weekend_intents(&state), 1);
    assert_eq!(
        crate::weekend_period_queue::queued_items_from_source(&root, "uc3_reconcile")
            .unwrap()
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// CAL-0i retires the legacy updater head; UC-3 keeps its own window and restart path.
#[tokio::test]
async fn uc3_wmy_updater_items_coexist() {
    let symbol = "UCW7G";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-updater", symbol).await;
    let updater_key = crate::weekend_period_queue::PeriodQueueKey {
        market: "us".into(),
        venue: "NAS".into(),
        symbol: symbol.into(),
        period: "W".into(),
        bucket_id: "2026-W38".into(),
    };
    // Offline old-format orphan, absent from the current roster. Opening the
    // queue must retire it without pinning the independent UC-3 correction.
    std::fs::write(std::path::Path::new(&root).join("candle-store/_weekend-period-queue.json"), serde_json::to_vec(&serde_json::json!({"schema_version":1,"items":[{
        "key":updater_key,"plan":{"target_manifest_hash":"old","calendar_manifest_hash":"old","eligibility_manifest_hash":"old"},"due_at":wed()-1000,"next_attempt_at":wed()-1000,"attempts":0,"state":"queued","exact_target":"2026-09-18","physical_ts":null,"calendar_snapshot":"old","eligibility_snapshot":"old","source_cursor":"kis_supplement","execution_cursor":"old","failure_count":0,"failed_at":null,"retry_count":0,"isolated":false,"isolated_at":null,"committed_at":null,"reason":null
    }]})).unwrap()).unwrap();
    let before = crate::weekend_period_queue::item_copy(&root, &updater_key)
        .unwrap()
        .unwrap();
    assert_eq!(
        before.state,
        crate::weekend_period_queue::PeriodQueueState::Completed
    );
    assert_eq!(
        before.reason.as_deref(),
        Some("cal0i_daily_campaign_owns_collection")
    );
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 102.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed() + 60,
        ),
    )
    .await;
    assert_eq!(
        resume_weekend_intents(&state),
        1,
        "updater item is not a UC-3 item"
    );
    let after = crate::weekend_period_queue::item_copy(&root, &updater_key)
        .unwrap()
        .unwrap();
    assert_eq!(before, after, "updater item untouched");
    set_provider(
        &provider,
        &[
            ("20260904", 102.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri()).await,
        WeekendTick::Done
    );
    assert!(!mock.seen.lock().unwrap().is_empty());
    assert_eq!(state_of(&root, symbol), QS::Completed);
    mock.server.abort();
}

/// 시도 소진: 매 창 미해결이면 3번째에 격리하고 남은 의무를 명시적 미해결로 남긴다. 새
/// 관측은 같은 항목을 다시 연다(시도 초기화).
#[tokio::test]
async fn uc3_wmy_exhausted_attempts_isolate_and_new_observation_reopens() {
    let symbol = "UCW7H";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-exhaust", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    set_provider(&provider, &[("20260918", 100.0)]); // 09-11 을 계속 빼먹는다
    let mut now = fri();
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        for _ in 0..20 {
            match weekend_tick(&state, &wkey(symbol), now).await {
                WeekendTick::Done => return,
                WeekendTick::Next => now += 1,
                WeekendTick::Wait(at) => now = at + 60,
            }
        }
        panic!("weekend driver did not finish within 20 ticks");
    })
    .await
    .expect("weekend driver did not finish within 30 seconds");
    let runs = recollections(&root);
    assert_eq!(runs.len(), 3, "{runs:#?}");
    assert!(runs.iter().all(|r| r["report"]["outcome"] == "unresolved"));
    let (item, st) = witem(&root, symbol);
    assert_eq!(item.state, QS::Isolated);
    assert_eq!(dates(&st), vec!["20260911"], "unresolved obligation kept");
    assert!(journal(&root)
        .iter()
        .any(|l| l["event"] == "weekend_isolated"
            && l["reason"] == "uc3_reconcile_attempts_exhausted"
            && l["unresolved"][0]["trading_date"] == "20260911"));
    let reopened = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 102.0),
                ("20260918", 100.0),
            ],
            now + 60,
        ),
    )
    .await;
    assert_eq!(reopened.submit, Some(Submit::Submitted), "{reopened:#?}");
    let (item, _) = witem(&root, symbol);
    assert_eq!((item.state, item.attempts), (QS::Queued, 0));
    mock.server.abort();
}

/// 완료된 항목이 같은 날짜 창의 새 교정을 막지 않는다(같은 항목을 다시 연다).
#[tokio::test]
async fn uc3_wmy_completed_item_reopens_for_same_window_correction() {
    let symbol = "UCW7I";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-reopen", symbol).await;
    let friday = us_session::local_yyyymmdd_hhmmss_to_epoch("20260925", "203000");
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            friday,
        ),
    )
    .await;
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), friday + 60).await,
        WeekendTick::Done
    );
    assert_eq!(state_of(&root, symbol), QS::Completed);
    let again = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 102.0),
                ("20260918", 100.0),
            ],
            friday + 300,
        ),
    )
    .await;
    assert_eq!(again.submit, Some(Submit::Submitted), "{again:#?}");
    assert_eq!(state_of(&root, symbol), QS::Queued);
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 102.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), friday + 360).await,
        WeekendTick::Done
    );
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260918").unwrap();
    assert_eq!(
        rows.iter()
            .find(|b| b.trading_date == "20260911")
            .unwrap()
            .close,
        102.0
    );
    mock.server.abort();
}

/// 수요일 관측(to=20260922)을 금요일 창에서 실행해도 edate 에서 잘린 부분 주봉은 저장하지 않는다.
#[tokio::test]
async fn uc3_weekend_partial_bucket_cut_at_request_end_is_not_stored() {
    let symbol = "UCW7J";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w7-partial", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    assert_eq!(witem(&root, symbol).1.to, "20260922");
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
            ("20260922", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri()).await,
        WeekendTick::Done
    );
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen[0]["body"]["g3204InBlock"]["edate"], "20260922");
    let run = recollections(&root).pop().unwrap();
    assert_eq!(run["report"]["outcome"], "succeeded", "{run}");
    assert_eq!(run["report"]["excluded_current"], 1, "{run}");
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260925").unwrap();
    assert!(rows.iter().all(|b| b.trading_date.as_str() <= "20260918"));
    mock.server.abort();
}

/// 포기(LS 없음 등): 구동기 없는 Queued 항목을 남기지 않고 격리하며 남은 의무를 명시한다.
#[tokio::test]
async fn uc3_weekend_give_up_isolates_own_item() {
    let symbol = "UCW7K";
    let (_root_dir, root, state, mock, _provider) = weekly_fixture("w7-give", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    let no_ls = engine(&root, None);
    assert_eq!(
        weekend_tick(&no_ls, &wkey(symbol), fri()).await,
        WeekendTick::Done
    );
    assert_eq!(state_of(&root, symbol), QS::Isolated);
    assert!(journal(&root)
        .iter()
        .any(|l| l["event"] == "weekend_isolated"
            && l["reason"].as_str().unwrap().contains("ls_unavailable")
            && l["unresolved"][0]["trading_date"] == "20260911"));
    assert!(
        crate::weekend_period_queue::queued_items_from_source(&root, "uc3_reconcile")
            .unwrap()
            .is_empty()
    );
    mock.server.abort();
}

/// 상한: 하한 밖 차이는 의무가 되지 않고, 이후 병합도 창을 하한 아래로 넓히지 않는다.
#[tokio::test]
async fn uc3_weekly_item_stays_inside_cap() {
    let symbol = "UCW7L";
    let root_dir = root("w7-cap");
    let root = root_dir.as_str().to_owned();
    std::mem::forget(crate::series_ledger_store::test_owner(&root));
    let calendar = TradingCalendar::load(&root);
    let settled = calendar.latest_settled(wed()).unwrap();
    let floor = fmt_date(cap_floor(&calendar, settled, daily_cap_days()));
    let mut fridays = Vec::new();
    let mut day = d("20260605");
    while day <= d("20260918") {
        fridays.push(fmt_date(day));
        day += chrono::Duration::days(7);
    }
    assert!("20260612" < floor.as_str(), "{floor}");
    seed(
        &root,
        "W",
        symbol,
        &fridays
            .iter()
            .map(|f| store_candle_d(f, 100.0))
            .collect::<Vec<_>>(),
    )
    .await;
    let provider: Vec<(String, f64)> = fridays
        .iter()
        .map(|f| {
            (
                f.clone(),
                if f == "20260612" || f == "20260911" {
                    101.0
                } else {
                    100.0
                },
            )
        })
        .collect();
    let responder: Responder = {
        let provider = provider.clone();
        Arc::new(move |_request: &Value| (200, g3204_payload(&provider)))
    };
    let mock = mock(responder, None).await;
    let state = engine(&root, Some(&mock.base));
    let api: Vec<(&str, f64)> = provider.iter().map(|(d, c)| (d.as_str(), *c)).collect();
    let report = observe_now(
        state.clone(),
        at(
            obs(
                symbol,
                "W",
                Some(weekly_api(&{
                    let mut rows = vec![("20260529", 100.0)];
                    rows.extend(api.iter().cloned());
                    rows
                })),
                None,
            ),
            wed(),
        ),
    )
    .await;
    assert_eq!(report.submit, Some(Submit::Submitted), "{report:#?}");
    let (_, st) = witem(&root, symbol);
    assert!(st.from >= floor && st.obligations.iter().all(|o| o.trading_date >= floor));
    assert_eq!(dates(&st), vec!["20260911"]);
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri()).await,
        WeekendTick::Done
    );
    let floor_sdate = us_session::shift_yyyymmdd(&floor, -14);
    for request in mock.seen.lock().unwrap().iter() {
        let sdate = request["body"]["g3204InBlock"]["sdate"].as_str().unwrap();
        assert!(
            sdate >= floor_sdate.as_str(),
            "sdate {sdate} < {floor_sdate}"
        );
    }
    let rows = read_store_window(&root, "W", symbol, "20260605", "20260918").unwrap();
    let close = |f: &str| rows.iter().find(|b| b.trading_date == f).unwrap().close;
    assert_eq!(close("20260612"), 100.0, "beyond-cap bucket untouched");
    assert_eq!(close("20260911"), 101.0);
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

// --- 수리 8 (Astra UC3R8-F01: 같은 좌표의 새 관측값) ---------------------------------------

/// 레지스트리(D·분봉): 진행 중 intent 에 같은 좌표의 다른 지문이 오면 중복이 아니라 합류다.
#[test]
fn uc3_registry_same_coordinate_new_fingerprint_is_not_a_duplicate() {
    let key = intent_key("UCFP", "D");
    let ob = |fp: &str| Obligation {
        key: 20260922,
        trading_date: "20260922".into(),
        kind: Kind::PriceMismatch,
        fingerprint: fp.into(),
    };
    let w = ("20260922".to_string(), "20260922".to_string());
    assert_eq!(
        submit(&key, w.clone(), &[ob("aaaa")], "20260101", 1),
        Submit::Submitted
    );
    assert_eq!(
        submit(&key, w.clone(), &[ob("aaaa")], "20260101", 1),
        Submit::SuppressedDuplicate
    );
    assert_eq!(
        submit(&key, w.clone(), &[ob("bbbb")], "20260101", 1),
        Submit::MergedFollowup
    );
    let follow = finish(&key, 1, vec![]).unwrap();
    assert_eq!(follow.obligations, vec![ob("bbbb")]);
}

/// W: 재수집이 101 을 쓰고 재조회까지 마친 뒤, 판정 직전에 같은 좌표의 102 관측이 합류하면
/// 그 의무는 남고 같은 항목이 다시 Queued 가 된다. 재기동 뒤에도 남아 있고, 다음 실행이
/// 102 로 교정한다.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uc3_wmy_newer_value_for_same_coordinate_during_run_requeues() {
    let symbol = "UCW8A";
    let (_root_dir, root, state, mock, provider) = weekly_fixture("w8-fp", symbol).await;
    observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 101.0),
                ("20260918", 100.0),
            ],
            wed(),
        ),
    )
    .await;
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 101.0),
            ("20260918", 100.0),
        ],
    );
    let pause = test_hooks::arm_finalize_pause(&root);
    let mut tick = {
        let state = state.clone();
        tokio::spawn(async move { weekend_tick(&state, &wkey(symbol), fri()).await })
    };
    wait_for_pause(&pause.0, &mut tick).await;
    // 판정 직전 — 같은 좌표(09-11)의 새 값 102.
    let newer = observe_now(
        state.clone(),
        wobs(
            symbol,
            &[
                ("20260904", 100.0),
                ("20260911", 102.0),
                ("20260918", 100.0),
            ],
            wed() + 90,
        ),
    )
    .await;
    assert_eq!(newer.submit, Some(Submit::MergedFollowup), "{newer:#?}");
    pause.1.add_permits(1);
    assert_eq!(join_after_pause(tick).await, WeekendTick::Next);
    let (item, st) = witem(&root, symbol);
    assert_eq!(
        item.state,
        QS::Queued,
        "not completed while a newer value is pending"
    );
    assert_eq!(dates(&st), vec!["20260911"]);
    assert_eq!(
        st.obligations.len(),
        1,
        "only the 102 observation remains: {st:#?}"
    );
    // 재기동 — 큐만으로 이어 간다.
    assert_eq!(resume_weekend_intents(&state), 1);
    assert_eq!(witem(&root, symbol).1.obligations, st.obligations);
    set_provider(
        &provider,
        &[
            ("20260904", 100.0),
            ("20260911", 102.0),
            ("20260918", 100.0),
        ],
    );
    assert_eq!(
        weekend_tick(&state, &wkey(symbol), fri() + 60).await,
        WeekendTick::Done
    );
    assert_eq!(state_of(&root, symbol), QS::Completed);
    let rows = read_store_window(&root, "W", symbol, "20260904", "20260918").unwrap();
    assert_eq!(
        rows.iter()
            .find(|b| b.trading_date == "20260911")
            .unwrap()
            .close,
        102.0
    );
    mock.server.abort();
}

/// Blockers 3: by-id reconcile resolves the immutable key, treats a missing or
/// empty Case 3 file as `ticker_lifecycle_unproven`, and its memo generation
/// changes when the by-id CSV is atomically replaced.
#[test]
fn b33b_s2b_reconcile_by_id_case3_missing_and_generation_change() {
    use crate::us_ticker_identity::coords;
    use crate::us_ticker_identity::identity_map::{
        AttributionGrade, IdentityMapStore, IdentityRecord, ValidityBasis,
    };

    fn record(
        symbol: &str,
        generation: u16,
        from: &str,
        to: Option<&str>,
    ) -> IdentityRecord {
        let mut record =
            IdentityRecord::new(symbol, "NAS", None, None, None, generation).unwrap();
        record.valid_from = Some(d(from));
        record.valid_to = to.map(d);
        record.validity_basis = ValidityBasis::RegistryOverride;
        record.grade = AttributionGrade::FinalProven;
        record.evidence_urls = vec!["https://example.test/filing".into()];
        record
    }

    fn row(day: &str) -> String {
        let ts = d(&day.replace('-', ""))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        crate::candle_csv::Row::legacy(Candle::new(ts, 100.0, 101.0, 99.0, 100.5, 10.0))
            .encode()
    }

    let root_dir = root("b33b-s2b-byid");
    let root = root_dir.as_str().to_owned();
    coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(&root));
    let old = record("S2BREC", 1, "2020-01-01", Some("2020-12-31"));
    let new = record("S2BREC", 2, "2021-01-01", None);
    let key = old.security_key().clone();
    store.register(old).unwrap();
    store.register(new).unwrap();

    let path = coords::by_id_csv_path(&root, "D", &key).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, [row("2020-06-01"), row("2020-06-02")].concat()).unwrap();

    let rows = read_store_window(&root, "D", "S2BREC", "20200601", "20200630").unwrap();
    assert_eq!(rows.len(), 2);

    let before = store_generation(&root, "D", "S2BREC");
    std::thread::sleep(std::time::Duration::from_millis(20));
    let replacement = path.with_extension("next");
    std::fs::write(
        &replacement,
        [row("2020-06-01"), row("2020-06-02"), row("2020-06-03")].concat(),
    )
    .unwrap();
    std::fs::rename(&replacement, &path).unwrap();
    let after = store_generation(&root, "D", "S2BREC");
    assert_ne!(before, after, "by-id CSV replacement must invalidate the memo");

    // Case 3 selected life with no stored bytes fails closed.
    std::fs::write(&path, b"").unwrap();
    let empty = read_store_window(&root, "D", "S2BREC", "20200601", "20200630")
        .unwrap_err();
    assert!(
        empty.contains("historical_data_unavailable: ticker_lifecycle_unproven"),
        "{empty}"
    );
    std::fs::remove_file(&path).unwrap();
    let missing = read_store_window(&root, "D", "S2BREC", "20200601", "20200630")
        .unwrap_err();
    assert!(
        missing.contains("historical_data_unavailable: ticker_lifecycle_unproven"),
        "{missing}"
    );
}
