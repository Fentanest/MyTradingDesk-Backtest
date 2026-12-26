//! Shared fixtures for candle_store update-checkpoint tests.
use super::*;
use std::time::Duration as StdDuration;

/// Loopback KIS daily-page gateway used by the checkpoint tests.
pub(super) struct Gateway {
    pub(super) url: String,
    pub(super) queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    pub(super) server: tokio::task::JoinHandle<()>,
}

/// Daily KIS mock. `hang_at` makes that 1-based request never answer, so a test
/// can drop the walk while earlier pages are durable but not yet merged.
pub(super) async fn gateway(dates: Vec<String>, hang_at: Option<usize>) -> Gateway {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let (seen, dates) = (seen.clone(), dates.clone());
                async move {
                    let number = {
                        let mut seen = seen.lock().unwrap();
                        seen.push(query.clone());
                        seen.len()
                    };
                    if hang_at == Some(number) {
                        std::future::pending::<()>().await;
                    }
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let rows: Vec<_> = dates
                        .iter()
                        .filter(|d| **d >= from && **d <= to)
                        .rev()
                        .map(|d| serde_json::json!({"stck_bsop_date": d, "stck_oprc": "10",
                            "stck_hgpr": "11", "stck_lwpr": "9", "stck_clpr": "10", "acml_vol": "5"}))
                        .collect();
                    let raw = serde_json::json!({"rt_cd":"0","msg_cd":"MCA00000","msg1":"ok","output2":rows}).to_string();
                    axum::Json(serde_json::json!({
                        "request": {"from": from, "to": to},
                        "response": serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw,
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Gateway { url, queries, server }
}

pub(super) fn fire() -> NaiveDate {
    fixture_now()
        .with_timezone(&crate::util::kst_offset())
        .date_naive()
}

pub(super) fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
}

pub(super) fn next_at_naive(value: &str) -> chrono::NaiveDateTime {
    chrono::DateTime::parse_from_rfc3339(value)
        .expect("retry deadline is RFC3339")
        .with_timezone(&crate::util::kst_offset())
        .naive_local()
}

pub(super) fn sched(root: &str) -> Value {
    crate::backfill_util::scheduler_status("kr", root)
}

pub(super) struct ParserHold {
    release: std::sync::mpsc::Sender<()>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ParserHold {
    pub(super) fn new(owner: &Arc<crate::series_ledger_store::StoreHandle>) -> Self {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let owner = owner.clone();
        let handle = std::thread::spawn(move || {
            let _parse = owner.parse.lock().unwrap();
            ready_tx.send(()).unwrap();
            let _ = release_rx.recv_timeout(StdDuration::from_secs(30));
        });
        ready_rx
            .recv_timeout(StdDuration::from_secs(5))
            .expect("parser holder acquired");
        Self { release: release_tx, handle: Some(handle) }
    }

    pub(super) fn release(mut self) {
        let _ = self.release.send(());
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}

impl Drop for ParserHold {
    fn drop(&mut self) {
        let _ = self.release.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(super) async fn seed_closed_ls(
    root: &str,
    venue: &str,
    period: &str,
    code: &str,
    rows: &[Candle],
) -> Result<usize> {
    use chrono::Datelike;
    let last = DateTime::from_timestamp(rows.iter().map(|r| r.ts).max().unwrap(), 0)
        .unwrap()
        .date_naive();
    let after = match period {
        "W" => last + Duration::days(7 - i64::from(last.weekday().num_days_from_monday())),
        "M" => last.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap(),
        "Y" => chrono::NaiveDate::from_ymd_opt(last.year() + 1, 1, 1).unwrap(),
        _ => last.succ_opt().unwrap(),
    };
    let raw = serde_json::to_string(rows).unwrap();
    crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            request_hash: crate::candle_csv::sha(b"closed LS period fixture"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: after.and_hms_opt(9, 0, 0).unwrap().and_utc().to_rfc3339(),
            ..Default::default()
        });
        merge_write(root, venue, period, code, rows).await
    })
    .await
}

/// `UpdateExecutor::execute` deterministic failure shared by fixture executors.
pub(super) fn fixture_execute_error() -> UpdateAttemptError {
    UpdateAttemptError {
        kind: UpdateErrorKind::Deterministic,
        error_class: "provider_response_invalid".into(),
        message: "fixture uses execute_kis".into(),
        retry_after_secs: None,
        proof_ids: vec![],
        basis_change: None,
    }
}

/// `UpdateExecutor::execute` successful single-row completion for fixture executors.
pub(super) fn fixture_complete(
    task: &UpdateTask,
    calls: &Arc<Mutex<Vec<String>>>,
) -> UpdateProviderSuccess {
    calls.lock().unwrap().push(task.key.clone());
    UpdateProviderSuccess::Complete {
        rows: 1,
        proof_ids: vec![task.code.clone()],
    }
}
