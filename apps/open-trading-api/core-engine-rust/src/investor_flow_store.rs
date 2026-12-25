//! U18: legacy LS CSV is read-only. KIS FHPTJ04160001 uses a separate raw-field
//! JSON series. First collection persists a KST cutover date; no pre-cutover or
//! duplicate date is overwritten. Units/classifications are never normalized to LS.
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use chrono::{Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::backfill_util::{timed_fetch, FETCH_TIMEOUT_RANGED};
use crate::candle_store::{self, collection_gate, normalize_venue};
use crate::ls_rest::{InvestorBreakdown, InvestorFlowRow};
use crate::state::EngineState;

/// Bounded official continuation requests per symbol.
const MAX_WINDOWS: usize = 40;

static RUNNING: AtomicBool = AtomicBool::new(false);
/// 데이터 루트까지 함께 기억한다. 테스트는 루트마다 진행 파일을 병렬로 쓰므로
/// 메모리 캐시가 다른 루트의 진행 상태를 답하면 안 된다(운영은 루트가 하나라 동작 불변).
static PROGRESS: Mutex<Option<(String, InvestorBackfillProgress)>> = Mutex::new(None);
static AUTO_BACKFILL_RESUME_ARMED: AtomicBool = AtomicBool::new(false);
static AUTO_UPDATE_RETRY_ARMED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct InvestorBackfillProgress {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    pub errors: usize,
    pub current: String,
    #[serde(default)]
    pub venues: Vec<String>,
    pub throttle_ms: u64,
    /// 백필이 걷어내려가는 과거 깊이(달력일).
    #[serde(default)]
    pub depth_days: i64,
    pub started_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    /// "venue:code" 완료 키 (resume 용).
    #[serde(default)]
    pub completed: HashSet<String>,
}

fn store_dir(data_root: &str) -> PathBuf {
    Path::new(data_root).join("investor-flow-store")
}

pub fn csv_path(data_root: &str, venue: &str, code: &str) -> PathBuf {
    store_dir(data_root)
        .join(normalize_venue(venue))
        .join(format!("{code}.csv"))
}

fn progress_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("kis").join("_progress.json")
}

struct InvestorProgressStore;

impl crate::backfill_util::ProgressStore for InvestorProgressStore {
    type Progress = InvestorBackfillProgress;

    fn store_dir(data_root: &str) -> PathBuf {
        store_dir(data_root)
    }

    fn progress_file() -> &'static str {
        "kis/_progress.json"
    }

    fn progress_path(data_root: &str) -> PathBuf {
        progress_path(data_root)
    }
}

fn completed_key(venue: &str, code: &str) -> String {
    format!("{}:{}", normalize_venue(venue), code)
}

/// 백필 기본 깊이(달력일). env `INVESTOR_BACKFILL_DAYS`, 기본 1095(약 3년).
pub fn default_backfill_days() -> i64 {
    std::env::var("INVESTOR_BACKFILL_DAYS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|d| *d > 0)
        .unwrap_or(1095)
}

// ---------------------------------------------------------------------------
// CSV (역)직렬화 — 컬럼 순서는 모듈 doc 참조. sign 은 문자열(1~5), 나머지 수치.
// ---------------------------------------------------------------------------

#[cfg(test)]
fn format_row(r: &InvestorFlowRow) -> String {
    let b = &r.investors;
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
        r.date,
        r.close,
        r.sign,
        r.change,
        r.diff_pct,
        r.volume,
        r.value,
        b.private_fund,
        b.securities,
        b.insurance,
        b.invest_trust,
        b.bank,
        b.merchant_bank,
        b.pension_fund,
        b.other_corp,
        b.individual,
        b.foreign_registered,
        b.foreign_unregistered,
        b.state_org,
        b.foreign_total,
        b.institution_total,
        b.other_total,
    )
}

fn parse_line(line: &str) -> Option<InvestorFlowRow> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() != 22 || parts[0].len() != 8 {
        return None;
    }
    let f = |i: usize| -> f64 { parts[i].trim().parse::<f64>().unwrap_or(0.0) };
    // date 는 반드시 8자리 숫자여야 랭킹/병합 키로 쓸 수 있다.
    if !parts[0].bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(InvestorFlowRow {
        date: parts[0].to_string(),
        close: f(1),
        sign: parts[2].trim().to_string(),
        change: f(3),
        diff_pct: f(4),
        volume: f(5),
        value: f(6),
        investors: InvestorBreakdown {
            private_fund: f(7),
            securities: f(8),
            insurance: f(9),
            invest_trust: f(10),
            bank: f(11),
            merchant_bank: f(12),
            pension_fund: f(13),
            other_corp: f(14),
            individual: f(15),
            foreign_registered: f(16),
            foreign_unregistered: f(17),
            state_org: f(18),
            foreign_total: f(19),
            institution_total: f(20),
            other_total: f(21),
        },
    })
}

/// (venue, code) 스토어를 date 오름차순으로 읽는다. 없으면 빈 벡터.
pub fn read_rows(data_root: &str, venue: &str, code: &str) -> Vec<InvestorFlowRow> {
    let Ok(text) = std::fs::read_to_string(csv_path(data_root, venue, code)) else {
        return vec![];
    };
    let mut out: Vec<InvestorFlowRow> = text.lines().filter_map(parse_line).collect();
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

#[cfg(test)]
fn write_rows(data_root: &str, venue: &str, code: &str, rows: &[InvestorFlowRow]) -> Result<()> {
    let path = csv_path(data_root, venue, code);
    let mut buf = String::with_capacity(rows.len() * 160);
    for r in rows {
        buf.push_str(&format_row(r));
    }
    // candle_store 와 공유하는 write-then-rename 원자적 쓰기: 중간 크래시가 완료
    // 마킹 뒤의 truncated 스토어를 남기지 못하게 한다.
    crate::backfill_util::write_atomic(&path, &buf)
}

/// Retired LS write boundary: compatibility callers cannot mutate history.
#[cfg(test)]
pub async fn merge_write(
    data_root: &str,
    venue: &str,
    code: &str,
    _new: &[InvestorFlowRow],
) -> Result<usize> {
    Ok(read_rows(data_root, venue, code).len())
}

#[derive(Serialize, Deserialize)]
pub struct KisSeries {
    pub source: String,
    pub tr: String,
    pub cutover_date: String,
    pub amount_unit: String,
    pub quantity_unit: String,
    pub equivalence_verified: bool,
    pub rows: BTreeMap<String, serde_json::Value>,
}
fn kis_path(root: &str, venue: &str, code: &str) -> PathBuf {
    store_dir(root)
        .join("kis")
        .join(normalize_venue(venue))
        .join(format!("{code}.json"))
}
fn read_kis(root: &str, venue: &str, code: &str) -> Result<Option<KisSeries>> {
    match std::fs::read(kis_path(root, venue, code)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
async fn append_kis(
    root: &str,
    venue: &str,
    code: &str,
    today: NaiveDate,
    rows: &[serde_json::Value],
) -> Result<usize> {
    let path = kis_path(root, venue, code);
    let lock = crate::backfill_util::file_lock(&path);
    let _guard = lock.lock().await;
    let legacy = read_rows(root, venue, code);
    let mut series = match read_kis(root, venue, code)? {
        Some(series) => series,
        None => {
            let cutover = legacy
                .iter()
                .filter_map(|r| parse_yyyymmdd_date(&r.date))
                .max()
                .and_then(|d| d.succ_opt())
                .unwrap_or(today)
                .max(today);
            KisSeries {
                source: "kis".into(),
                tr: "FHPTJ04160001".into(),
                cutover_date: yyyymmdd(cutover),
                amount_unit: "million_KRW_documented_unverified".into(),
                quantity_unit: "shares".into(),
                equivalence_verified: false,
                rows: BTreeMap::new(),
            }
        }
    };
    let legacy_dates: HashSet<_> = legacy.iter().map(|r| r.date.as_str()).collect();
    for row in rows {
        let date = row["stck_bsop_date"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("KIS date missing"))?;
        let parsed =
            parse_yyyymmdd_date(date).ok_or_else(|| anyhow::anyhow!("invalid KIS date"))?;
        // Exclude the current provisional day. Keep the first stored daily observation.
        if date >= series.cutover_date.as_str()
            && parsed < today
            && !legacy_dates.contains(date)
            && !candle_store::is_ingestion_excluded(code)
        {
            series
                .rows
                .entry(date.into())
                .or_insert_with(|| row.clone());
        }
    }
    let count = series.rows.len();
    crate::backfill_util::write_atomic(&path, &serde_json::to_string(&series)?)?;
    Ok(count)
}

/// KIS `FHPTJ04160001` daily rows for the BT indicators (date ascending). Reads
/// ONLY the KIS JSON series; the legacy LS CSV is never read or mixed (U18). A
/// missing file or empty series is `Ok(vec![])` so the caller can fail closed.
pub fn read_kis_flow_rows(
    data_root: &str,
    venue: &str,
    code: &str,
) -> Result<Vec<crate::graph_runtime::model::RuntimeInvestorFlowRow>, String> {
    let Some(series) = read_kis(data_root, venue, code).map_err(|e| e.to_string())? else {
        return Ok(vec![]);
    };
    let num = |row: &serde_json::Value, key: &str| -> f64 {
        match &row[key] {
            serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
            serde_json::Value::Number(number) => number.as_f64(),
            _ => None,
        }
        .filter(|v| v.is_finite())
        .unwrap_or(f64::NAN)
    };
    // BTreeMap iteration is date-ascending.
    Ok(series
        .rows
        .iter()
        .map(|(date, row)| crate::graph_runtime::model::RuntimeInvestorFlowRow {
            date: date.clone(),
            foreign_amount: num(row, "frgn_ntby_tr_pbmn"),
            foreign_qty: num(row, "frgn_ntby_qty"),
            inst_amount: num(row, "orgn_ntby_tr_pbmn"),
            inst_qty: num(row, "orgn_ntby_qty"),
            retail_amount: num(row, "prsn_ntby_tr_pbmn"),
            retail_qty: num(row, "prsn_ntby_qty"),
        })
        .collect())
}

/// Coverage of a requested backtest window against the KIS-only investor-flow
/// store. A missing store or a window with zero overlapping days is a user-facing
/// refusal; a partial window keeps the rows and reports the uncovered range.
pub struct KisFlowCoverage {
    pub rows: Vec<crate::graph_runtime::model::RuntimeInvestorFlowRow>,
    pub warning: Option<String>,
}

fn coverage_day(value: &str) -> Option<(String, String)> {
    let date = crate::util::parse_ymd_flexible(value)?;
    Some((yyyymmdd(date), date.format("%Y-%m-%d").to_string()))
}

fn display_day(ymd: &str) -> String {
    NaiveDate::parse_from_str(ymd, "%Y%m%d")
        .map(|date| date.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| ymd.to_string())
}

/// Single shared preflight/execution check for KIS investor-flow coverage.
pub fn validate_kis_flow_coverage(
    root: &str,
    venue: &str,
    symbol: &str,
    start_date: &str,
    end_date: &str,
) -> Result<KisFlowCoverage, String> {
    let Some((req_start_ymd, req_start)) = coverage_day(start_date) else {
        return Err(format!("INVESTOR_FLOW_UNAVAILABLE: {symbol}: 요청 시작일({start_date})을 해석할 수 없습니다. 조회 기간을 확인해 주세요."));
    };
    let Some((req_end_ymd, req_end)) = coverage_day(end_date) else {
        return Err(format!("INVESTOR_FLOW_UNAVAILABLE: {symbol}: 요청 종료일({end_date})을 해석할 수 없습니다. 조회 기간을 확인해 주세요."));
    };
    let rows = read_kis_flow_rows(root, venue, symbol)?;
    if rows.is_empty() {
        return Err(format!(
            "INVESTOR_FLOW_UNAVAILABLE: {symbol}: 요청 기간 {req_start}~{req_end}에 해당하는 한투 일별 투자자 수급 자료가 없습니다(확보 기간: 없음). 수급 자료를 먼저 수집해 주세요."
        ));
    }
    let overlaps = rows.iter().any(|row| {
        row.date.as_str() >= req_start_ymd.as_str() && row.date.as_str() <= req_end_ymd.as_str()
    });
    let avail_first_ymd = rows.first().map(|row| row.date.as_str()).unwrap_or_default();
    let avail_last_ymd = rows.last().map(|row| row.date.as_str()).unwrap_or_default();
    let avail_first = display_day(avail_first_ymd);
    let avail_last = display_day(avail_last_ymd);
    if !overlaps {
        return Err(format!(
            "INVESTOR_FLOW_UNAVAILABLE: {symbol}: 요청 기간 {req_start}~{req_end}에 해당하는 한투 일별 투자자 수급 자료가 없습니다(확보 기간: {avail_first}~{avail_last}). 조회 기간을 확보 기간 안으로 조정해 주세요."
        ));
    }
    let warning = if avail_first_ymd > req_start_ymd.as_str() || avail_last_ymd < req_end_ymd.as_str() {
        Some(format!(
            "{symbol}: 한투 일별 투자자 수급 확보 기간({avail_first}~{avail_last})이 요청 기간({req_start}~{req_end})의 일부만 포함합니다. 미확보 일자는 계산에서 제외됩니다."
        ))
    } else {
        None
    };
    Ok(KisFlowCoverage { rows, warning })
}

/// Consumers receive independent provider series, including raw KIS field names.
pub fn read_series(
    root: &str,
    venue: &str,
    code: &str,
    from: &str,
    to: &str,
) -> Result<serde_json::Value> {
    let mut kis = read_kis(root, venue, code)?;
    let legacy: Vec<_> = read_rows(root, venue, code)
        .into_iter()
        .filter(|r| r.date.as_str() >= from && r.date.as_str() <= to)
        .collect();
    if let Some(series) = &mut kis {
        series
            .rows
            .retain(|d, _| d.as_str() >= from && d.as_str() <= to);
    }
    Ok(
        serde_json::json!({"code":code,"venue":normalize_venue(venue),"series":[
            {"source":"ls","tr":"t1702","read_only":true,"amount_unit":"million_KRW","rows":legacy},
            kis
        ]}),
    )
}

// ---------------------------------------------------------------------------
// 랭킹 스캔 — 특정 일자의 (code → row) 를 스토어 전 종목에서 모은다.
// ---------------------------------------------------------------------------




// ---------------------------------------------------------------------------
// 백필 / 업데이트 (candle_store::run_backfill / run_update 미러, RUNNING 락 별도)
// ---------------------------------------------------------------------------

fn load_progress(data_root: &str) -> InvestorBackfillProgress {
    <InvestorProgressStore as crate::backfill_util::ProgressStore>::load_progress(data_root)
}

fn save_progress(data_root: &str, progress: &InvestorBackfillProgress) {
    <InvestorProgressStore as crate::backfill_util::ProgressStore>::save_progress(data_root, progress);
    *PROGRESS.lock().unwrap() = Some((data_root.to_owned(), progress.clone()));
}

/// 현재 백필 진행 상태 (같은 루트의 메모리 사본 우선, 없으면 on-disk 체크포인트).
pub fn current_progress(data_root: &str) -> InvestorBackfillProgress {
    if let Some(progress) = <InvestorProgressStore as crate::backfill_util::ProgressStore>::cached_progress(
        &PROGRESS,
        data_root,
    ) {
        return progress;
    }
    load_progress(data_root)
}

pub fn is_running() -> bool {
    <InvestorProgressStore as crate::backfill_util::ProgressStore>::is_running(&RUNNING)
}

fn yyyymmdd(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

fn parse_yyyymmdd_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y%m%d").ok()
}

fn collection_paused(root: &str, automatic: bool) -> bool {
    collection_gate::is_shutting_down(root)
        || automatic && collection_gate::automatic_collection_paused(root)
}

fn auto_maintenance_stop(root: &str) -> bool {
    !collection_gate::is_shutting_down(root)
        && !collection_gate::paused(root)
        && collection_gate::maintenance_requested(root)
}

async fn wait_for_automatic_collection_open(root: &str) -> bool {
    loop {
        if collection_gate::is_shutting_down(root) {
            return false;
        }
        if !collection_gate::automatic_collection_paused(root) {
            return true;
        }
        let changed = collection_gate::changed(root);
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !collection_gate::automatic_collection_paused(root) {
            return true;
        }
        tokio::select! {
            _ = collection_gate::wait_for_shutdown(root) => return false,
            _ = &mut notified => {}
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
        }
    }
}

fn arm_auto_retry(
    state: Arc<EngineState>,
    flag: &'static std::sync::atomic::AtomicBool,
    kind: AutoRetryKind,
) {
    if flag.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        let root = state.data_root.clone();
        let open = wait_for_automatic_collection_open(&root).await;
        flag.store(false, Ordering::SeqCst);
        if open {
            match kind {
                AutoRetryKind::Backfill => resume_investor_backfill(state),
                AutoRetryKind::Update {
                    venues,
                    throttle_ms,
                    days,
                } => run_daily_update(&state, &venues, throttle_ms, days).await,
            }
        }
    });
}

enum AutoRetryKind {
    Backfill,
    Update {
        venues: Vec<String>,
        throttle_ms: u64,
        days: i64,
    },
}

fn arm_auto_backfill_resume(state: Arc<EngineState>) {
    arm_auto_retry(
        state,
        &AUTO_BACKFILL_RESUME_ARMED,
        AutoRetryKind::Backfill,
    );
}

fn arm_auto_update_retry(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    days: i64,
) {
    arm_auto_retry(
        state,
        &AUTO_UPDATE_RETRY_ARMED,
        AutoRetryKind::Update {
            venues,
            throttle_ms,
            days,
        },
    );
}

fn note_auto_pause(state: &Arc<EngineState>, automatic: bool, backfill: bool) {
    if !automatic || !auto_maintenance_stop(&state.data_root) {
        return;
    }
    if backfill {
        arm_auto_backfill_resume(state.clone());
    }
}

// A scheduled collector owns its writer through persistence, but a drain
// should interrupt the idle throttle even if the configured delay is long.
async fn wait_for_next_symbol(root: &str, automatic: bool, throttle_ms: u64) -> bool {
    let delay = tokio::time::sleep(std::time::Duration::from_millis(throttle_ms.max(1)));
    let changed = collection_gate::changed(root);
    tokio::pin!(delay);
    loop {
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if collection_paused(root, automatic) {
            return false;
        }
        tokio::select! {
            _ = &mut delay => return true,
            _ = &mut notified => {}
        }
    }
}

/// KIS pages retain their original fields; gateway enforces the shared key budget.
/// False means collection paused before the symbol could be completed.
async fn backfill_symbol(
    state: &EngineState,
    venue: &str,
    code: &str,
    depth_days: i64,
    automatic: bool,
) -> Result<bool> {
    if collection_paused(&state.data_root, automatic) {
        return Ok(false);
    }
    let today = crate::util::today_kst_date();
    // Persist the transition even when the first response has no eligible closed day.
    append_kis(&state.data_root, venue, code, today, &[]).await?;
    let series = read_kis(&state.data_root, venue, code)?.expect("persisted transition");
    let floor = (today - Duration::days(depth_days.max(1))).max(
        parse_yyyymmdd_date(&series.cutover_date)
            .ok_or_else(|| anyhow::anyhow!("invalid cutover"))?,
    );
    let cursor = today
        .pred_opt()
        .ok_or_else(|| anyhow::anyhow!("invalid today"))?;
    if cursor < floor {
        return Ok(true);
    }
    let market = match normalize_venue(venue) {
        "nxt" => "NX",
        "unified" => "UN",
        _ => "J",
    };
    let mut cont = "";
    let mut oldest_seen = today;
    for _ in 0..MAX_WINDOWS {
        if collection_paused(&state.data_root, automatic) {
            return Ok(false);
        }
        let envelope: serde_json::Value =
            timed_fetch(FETCH_TIMEOUT_RANGED, "KIS FHPTJ04160001", async {
                Ok(state
                    .http
                    .get(format!(
                        "{}/internal/candle-ingestion/investor-flow/{}",
                        state.gateway_internal_url.trim_end_matches('/'),
                        code
                    ))
                    .query(&[
                        ("venue", market),
                        ("date", yyyymmdd(cursor).as_str()),
                        ("cont", cont),
                    ])
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?)
            })
            .await?;
        let raw = envelope["raw_response"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("KIS raw response missing"))?;
        anyhow::ensure!(
            envelope["response_sha256"].as_str()
                == Some(crate::candle_csv::sha(raw.as_bytes()).as_str()),
            "KIS response hash mismatch"
        );
        let payload: serde_json::Value = serde_json::from_str(raw)?;
        anyhow::ensure!(payload["rt_cd"] == "0", "KIS investor response failed");
        let rows = payload["output2"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("KIS output2 missing"))?;
        append_kis(&state.data_root, venue, code, today, rows).await?;
        let earliest = rows
            .iter()
            .filter_map(|r| r["stck_bsop_date"].as_str().and_then(parse_yyyymmdd_date))
            .min();
        let Some(earliest) = earliest else {
            return Ok(true);
        };
        if earliest <= floor || !matches!(envelope["tr_cont"].as_str(), Some("M" | "F")) {
            return Ok(true);
        }
        anyhow::ensure!(
            earliest < oldest_seen,
            "KIS investor continuation made no progress"
        );
        oldest_seen = earliest;
        cont = "N";
    }
    anyhow::bail!("KIS investor page budget exhausted")
}

async fn run_investor_backfill(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    depth_days: i64,
    collector: Option<collection_gate::Writer>,
) {
    let automatic = collector.is_some();
    if collection_paused(&state.data_root, automatic) {
        tracing::info!(
            reason = if collection_gate::is_shutting_down(&state.data_root) { "core_engine_shutting_down" } else { "collectors_paused" },
            "automatic investor backfill stopped before processing its checkpoint"
        );
        note_auto_pause(&state, automatic, true);
        return;
    }
    let symbols: Vec<_> = candle_store::load_symbols(&state.data_root)
        .into_iter()
        .filter(|symbol| !candle_store::is_ingestion_excluded(&symbol.code))
        .collect();
    let mut progress = load_progress(&state.data_root);
    progress.errors = 0; // per-run
    progress.running = true;
    progress.venues = venues.clone();
    progress.throttle_ms = throttle_ms;
    progress.depth_days = depth_days;
    progress.total = symbols.len() * venues.len();
    progress.started_at = Utc::now().to_rfc3339();
    progress.finished_at = None;
    progress.done = progress.completed.len();
    save_progress(&state.data_root, &progress);

    for venue in &venues {
        for symbol in &symbols {
            if collection_gate::is_shutting_down(&state.data_root) {
                return;
            }
            let key = completed_key(venue, &symbol.code);
            if progress.completed.contains(&key) {
                continue;
            }
            progress.current = key.clone();
            progress.updated_at = Utc::now().to_rfc3339();
            save_progress(&state.data_root, &progress);

            match backfill_symbol(&state, venue, &symbol.code, depth_days, automatic).await {
                Ok(true) => {
                    progress.completed.insert(key);
                }
                Ok(false) => {
                    tracing::info!(
                        reason = if collection_gate::is_shutting_down(&state.data_root) { "core_engine_shutting_down" } else { "collectors_paused" },
                        venue = %venue,
                        symbol = %symbol.code,
                        "automatic investor backfill stopped with its checkpoint preserved"
                    );
                    note_auto_pause(&state, automatic, true);
                    return;
                }
                Err(err) => {
                    tracing::debug!(
                        "investor backfill failed for {venue}/{}: {err}",
                        symbol.code
                    );
                    progress.errors += 1;
                }
            }
            progress.done = progress.completed.len();
            save_progress(&state.data_root, &progress);
            if !wait_for_next_symbol(&state.data_root, automatic, throttle_ms).await {
                tracing::info!(
                    reason = if collection_gate::is_shutting_down(&state.data_root) { "core_engine_shutting_down" } else { "collectors_paused" },
                    "automatic investor backfill stopped with its checkpoint preserved"
                );
                note_auto_pause(&state, automatic, true);
                return;
            }
        }
    }

    progress.running = false;
    progress.current = String::new();
    progress.finished_at = Some(Utc::now().to_rfc3339());
    save_progress(&state.data_root, &progress);
}

enum InvestorJobKind {
    Backfill { depth_days: i64 },
    Update { days: i64 },
}

fn spawn_investor_job(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    kind: InvestorJobKind,
) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(
        &state.data_root,
        match kind {
            InvestorJobKind::Backfill { .. } => "investor_backfill",
            InvestorJobKind::Update { .. } => "investor_update",
        },
    );
    let Ok(writer) = collection_gate::enter_named_writer(&state.data_root, "investor_flow") else {
        return false;
    };
    crate::backfill_util::spawn_exclusive(&RUNNING, async move {
        let _writer = writer;
        match kind {
            InvestorJobKind::Backfill { depth_days } => {
                run_investor_backfill(state, venues, throttle_ms, depth_days, None).await;
            }
            InvestorJobKind::Update { days } => {
                run_investor_update(state, venues, throttle_ms, days, None).await;
            }
        }
    })
}

/// 전 종목 투자자 흐름 백필을 백그라운드로 시작한다. 이미 돌고 있으면 false.
/// RUNNING 락은 candle 백필과 별도(동시 실행 시 LsAuth::pace() 가 직렬화).
pub fn spawn_investor_backfill(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    depth_days: i64,
) -> bool {
    spawn_investor_job(
        state,
        venues,
        throttle_ms,
        InvestorJobKind::Backfill { depth_days },
    )
}

/// At startup only, resume a previously interrupted checkpoint if collection is open.
pub(crate) fn resume_investor_backfill(state: Arc<EngineState>) {
    let checkpoint = current_progress(&state.data_root);
    if !checkpoint.running {
        return;
    }
    let collector = match collection_gate::collector(&state.data_root) {
        Ok(collector) => collector,
        Err(err) => {
            if auto_maintenance_stop(&state.data_root) {
                arm_auto_backfill_resume(state.clone());
            }
            tracing::info!(
                reason = %err,
                "skipping automatic investor backfill checkpoint resume"
            );
            return;
        }
    };
    let venues = if checkpoint.venues.is_empty() {
        candle_store::parse_venues("krx")
    } else {
        checkpoint.venues
    };
    let throttle_ms = if checkpoint.throttle_ms == 0 {
        200
    } else {
        checkpoint.throttle_ms
    };
    let depth_days = if checkpoint.depth_days <= 0 {
        default_backfill_days()
    } else {
        checkpoint.depth_days
    };
    if crate::backfill_util::spawn_exclusive(
        &RUNNING,
        run_investor_backfill(state, venues.clone(), throttle_ms, depth_days, Some(collector)),
    ) {
        tracing::info!(
            "investor backfill: resuming interrupted run from checkpoint (venues={venues:?}, throttle_ms={throttle_ms}, depth_days={depth_days})"
        );
    }
}

async fn run_investor_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    days: i64,
    collector: Option<collection_gate::Writer>,
) {
    let automatic = collector.is_some();
    let symbols: Vec<_> = candle_store::load_symbols(&state.data_root)
        .into_iter()
        .filter(|s| !candle_store::is_ingestion_excluded(&s.code))
        .collect();
    for venue in &venues {
        for symbol in &symbols {
            match backfill_symbol(&state, venue, &symbol.code, days, automatic).await {
                Ok(true) => {}
                Ok(false) => {
                    tracing::info!(
                        reason = if collection_gate::is_shutting_down(&state.data_root) { "core_engine_shutting_down" } else { "collectors_paused" },
                        venue = %venue,
                        symbol = %symbol.code,
                        "automatic investor update stopped before its next request"
                    );
                    if automatic && auto_maintenance_stop(&state.data_root) {
                        arm_auto_update_retry(
                            state.clone(),
                            venues.to_vec(),
                            throttle_ms,
                            days,
                        );
                    }
                    return;
                }
                Err(err) => tracing::warn!(
                    "KIS investor update failed for {venue}/{}: {err}",
                    symbol.code
                ),
            }
            if !wait_for_next_symbol(&state.data_root, automatic, throttle_ms).await {
                tracing::info!(
                    reason = if collection_gate::is_shutting_down(&state.data_root) { "core_engine_shutting_down" } else { "collectors_paused" },
                    "automatic investor update stopped before its next request"
                );
                if automatic && auto_maintenance_stop(&state.data_root) {
                    arm_auto_update_retry(
                        state.clone(),
                        venues.to_vec(),
                        throttle_ms,
                        days,
                    );
                }
                return;
            }
        }
    }
}

/// 마감 후 증분 업데이트(최근 `days` 일 재조회·병합)를 백그라운드로 시작한다.
/// 백필과 같은 RUNNING 락을 공유해 같은 파일 동시 쓰기를 막는다.
pub fn spawn_investor_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    days: i64,
) -> bool {
    spawn_investor_job(state, venues, throttle_ms, InvestorJobKind::Update { days })
}

fn try_spawn_daily_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    days: i64,
) -> Result<bool> {
    let collector = collection_gate::collector(&state.data_root)?;
    Ok(crate::backfill_util::spawn_exclusive(
        &RUNNING,
        run_investor_update(state, venues, throttle_ms, days, Some(collector)),
    ))
}

async fn run_daily_update(state: &Arc<EngineState>, venues: &[String], throttle_ms: u64, days: i64) {
    // Retry RUNNING contention for up to 12 hours. Closed collection admission
    // ends this scheduled occurrence; the outer loop waits for the next time.
    for attempt in 1..=72 {
        match try_spawn_daily_update(state.clone(), venues.to_vec(), throttle_ms, days) {
            Ok(false) if attempt < 72 => {
                tokio::select! {
                    _ = collection_gate::wait_for_shutdown(&state.data_root) => return,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(600)) => {}
                }
            }
            Ok(_) => break,
            Err(err) => {
                if auto_maintenance_stop(&state.data_root) && attempt < 72 {
                    tracing::info!(
                        reason = %err,
                        attempt,
                        "scheduled investor update waiting for automatic maintenance window"
                    );
                    if !wait_for_automatic_collection_open(&state.data_root).await {
                        return;
                    }
                    continue;
                }
                tracing::info!(reason = %err, "skipping scheduled investor update");
                break;
            }
        }
    }
}

/// "HH:MM"(KST) 파싱 — 기본 16:40 (KRX 15:30 마감 + 수급 확정 이후).
/// candle 국장 갱신은 2026-10-22 부터 20:10(KRX 애프터 종료 뒤)이라 그 전에 시작한다.
fn parse_hhmm(s: &str) -> (u32, u32) {
    crate::util::parse_hhmm_tuple(s).unwrap_or((16, 40))
}

/// 일일 스케줄러: 마감 후 1회 investor update (candle spawn_daily_updater 패턴).
/// env: `INVESTOR_UPDATE_ENABLED`(기본 true), `INVESTOR_UPDATE_AT`(기본 16:40),
/// `INVESTOR_UPDATE_VENUES`(기본 krx), `INVESTOR_UPDATE_DAYS`(기본 14),
/// `INVESTOR_UPDATE_THROTTLE_MS`(기본 250).
pub fn spawn_daily_updater(state: Arc<EngineState>) {
    let enabled = std::env::var("INVESTOR_UPDATE_ENABLED")
        .map(|v| {
            !matches!(
                v.trim().to_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            )
        })
        .unwrap_or(true);
    if !enabled {
        return;
    }
    let (hh, mm) = parse_hhmm(
        std::env::var("INVESTOR_UPDATE_AT")
            .unwrap_or_default()
            .trim(),
    );
    let venues = candle_store::parse_venues(
        &std::env::var("INVESTOR_UPDATE_VENUES").unwrap_or_else(|_| "krx".to_string()),
    );
    let days = std::env::var("INVESTOR_UPDATE_DAYS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|d| *d > 0)
        .unwrap_or(14);
    let throttle_ms = std::env::var("INVESTOR_UPDATE_THROTTLE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(250);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = collection_gate::wait_for_shutdown(&state.data_root) => return,
                _ = tokio::time::sleep(crate::util::wait_until_next_kst_hhmm(hh, mm)) => {}
            }
            run_daily_update(&state, &venues, throttle_ms, days).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // These tests exercise the real process-wide RUNNING lock.
    static AUTO_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct AutoFixture {
        state: Arc<EngineState>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
        first_request: Arc<tokio::sync::Notify>,
        release_response: Arc<tokio::sync::Notify>,
        first_date: String,
        server: tokio::task::JoinHandle<()>,
    }

    impl AutoFixture {
        async fn new(hold_first: bool) -> Self {
            let dir = std::env::temp_dir().join(format!("ifs-auto-{}", crate::candle_wal::tx_id()));
            let root = dir.to_str().unwrap();
            let master = dir.join("shared/catalog/kr/symbols.json");
            std::fs::create_dir_all(master.parent().unwrap()).unwrap();
            std::fs::write(
                master,
                r#"[{"code":"005930","name":"fixture","market":"KOSPI"}]"#,
            )
            .unwrap();
            let today = crate::util::today_kst_date();
            append_kis(root, "krx", "005930", today - Duration::days(3), &[])
                .await
                .unwrap();
            let first_date = yyyymmdd(today - Duration::days(1));
            let second_date = yyyymmdd(today - Duration::days(2));
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let first_request = Arc::new(tokio::sync::Notify::new());
            let release_response = Arc::new(tokio::sync::Notify::new());
            let app = axum::Router::new().route(
                "/internal/candle-ingestion/investor-flow/005930",
                axum::routing::get({
                    let (calls, first_request, release_response, first_date) = (
                        calls.clone(),
                        first_request.clone(),
                        release_response.clone(),
                        first_date.clone(),
                    );
                    move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                        let (calls, first_request, release_response, first_date, second_date) = (
                            calls.clone(),
                            first_request.clone(),
                            release_response.clone(),
                            first_date.clone(),
                            second_date.clone(),
                        );
                        async move {
                            let n = calls.fetch_add(1, Ordering::SeqCst);
                            if hold_first && n == 0 {
                                first_request.notify_one();
                                release_response.notified().await;
                            }
                            let continuation = query["cont"] == "N";
                            let raw = serde_json::json!({
                                "rt_cd":"0",
                                "output2":[{"stck_bsop_date":if continuation { second_date } else { first_date }}],
                            })
                            .to_string();
                            axum::Json(serde_json::json!({
                                "response_sha256":crate::candle_csv::sha(raw.as_bytes()),
                                "raw_response":raw,
                                "tr_cont":if continuation { "" } else { "M" },
                            }))
                        }
                    }
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let gateway_internal_url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let state = Arc::new(EngineState {
                candles: crate::candle::CandleStore::new(),
                historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
                http: reqwest::Client::builder().no_proxy().build().unwrap(),
                ls_auth: None,
                candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
                data_root: root.to_owned(),
                gateway_internal_url,
                backtest_jobs: crate::backtester::JobStore::new(),
            });
            Self { state, calls, first_request, release_response, first_date, server }
        }

        fn root(&self) -> &str {
            &self.state.data_root
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        async fn scheduled_tick(&self) {
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                run_daily_update(&self.state, &["krx".into()], 1, 3),
            )
            .await
            .expect("the scheduled occurrence must either launch or stop without retrying");
        }

        async fn wait_for_worker(&self) {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                while is_running() {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("the investor worker must finish");
        }
    }

    impl Drop for AutoFixture {
        fn drop(&mut self) {
            self.server.abort();
            let _ = std::fs::remove_dir_all(self.root());
        }
    }

    #[tokio::test]
    async fn investor_gate_daily_tick_paused_sends_zero() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(false).await;
        assert_eq!(collection_gate::control(fixture.root(), "drain").unwrap()["drained"], true);
        fixture.scheduled_tick().await;
        fixture.wait_for_worker().await;
        assert_eq!(fixture.calls(), 0);
    }

    #[tokio::test]
    async fn investor_gate_drain_saves_current_response_and_blocks_continuation() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(true).await;
        fixture.scheduled_tick().await;
        tokio::time::timeout(std::time::Duration::from_secs(5), fixture.first_request.notified())
            .await
            .expect("the fake gateway must receive the first request");
        let draining = collection_gate::control(fixture.root(), "drain").unwrap();
        fixture.release_response.notify_one();
        fixture.wait_for_worker().await;

        let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
        assert!(stored.rows.contains_key(&fixture.first_date));
        assert_eq!(fixture.calls(), 1, "a continuation is a new request");
        assert_eq!(draining["drained"], false);
        assert_eq!(draining["writers"], 1);
        assert_eq!(collection_gate::control(fixture.root(), "status").unwrap()["drained"], true);
    }

    #[tokio::test]
    async fn investor_gate_next_daily_tick_after_resume_updates_normally() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(false).await;
        collection_gate::control(fixture.root(), "drain").unwrap();
        collection_gate::control(fixture.root(), "resume").unwrap();
        fixture.scheduled_tick().await;
        fixture.wait_for_worker().await;

        let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
        assert_eq!(fixture.calls(), 2);
        assert_eq!(stored.rows.len(), 2);
    }

    #[tokio::test]
    async fn investor_gate_startup_paused_sends_zero_and_preserves_checkpoint() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(false).await;
        let checkpoint = r#"{"running":true,"total":1,"done":0,"errors":0,"current":"krx:005930","venues":["krx"],"throttle_ms":1,"depth_days":3,"started_at":"","updated_at":"","finished_at":null,"completed":[]}"#;
        let path = progress_path(fixture.root());
        crate::backfill_util::write_atomic(&path, checkpoint).unwrap();
        collection_gate::control(fixture.root(), "drain").unwrap();
        resume_investor_backfill(fixture.state.clone());
        fixture.wait_for_worker().await;

        assert_eq!(fixture.calls(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), checkpoint);
    }

    #[tokio::test]
    async fn bt165_auto_daily_update_admission_waits_for_maintenance_release() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(false).await;
        let request = collection_gate::request_auto_maintenance(
            fixture.root(),
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            1,
        )
        .unwrap();
        let state = fixture.state.clone();
        let task = tokio::spawn(async move {
            run_daily_update(&state, &["krx".into()], 1, 3).await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert!(!task.is_finished(), "admission waits while auto maintenance is pending");
        assert_eq!(fixture.calls(), 0);
        drop(request);
        tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("release lets the occurrence retry")
            .unwrap();
        fixture.wait_for_worker().await;
        let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
        assert_eq!(fixture.calls(), 2);
        assert_eq!(stored.rows.len(), 2);
    }

    #[tokio::test]
    async fn bt165_auto_daily_update_midrun_stop_retries_after_release() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(true).await;
        fixture.scheduled_tick().await;
        tokio::time::timeout(std::time::Duration::from_secs(5), fixture.first_request.notified())
            .await
            .expect("first request reaches gateway");
        let request = collection_gate::request_auto_maintenance(
            fixture.root(),
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            1,
        )
        .unwrap();
        fixture.release_response.notify_one();
        fixture.wait_for_worker().await;
        let stopped = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
        assert!(stopped.rows.contains_key(&fixture.first_date));
        assert_eq!(stopped.rows.len(), 1, "continuation stops once maintenance is requested");
        assert_eq!(fixture.calls(), 1);
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(fixture.calls(), 1, "retry waits for window release");
        drop(request);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
                if stored.rows.len() == 2 && !is_running() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("release retries the interrupted automatic daily update");
        assert_eq!(fixture.calls(), 3);
    }

    #[tokio::test]
    async fn bt165_auto_backfill_interrupted_resumes_after_release() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(true).await;
        let checkpoint = r#"{"running":true,"total":1,"done":0,"errors":0,"current":"krx:005930","venues":["krx"],"throttle_ms":1,"depth_days":3,"started_at":"","updated_at":"","finished_at":null,"completed":[]}"#;
        let path = progress_path(fixture.root());
        crate::backfill_util::write_atomic(&path, checkpoint).unwrap();
        resume_investor_backfill(fixture.state.clone());
        tokio::time::timeout(std::time::Duration::from_secs(5), fixture.first_request.notified())
            .await
            .expect("first request reaches gateway");
        let request = collection_gate::request_auto_maintenance(
            fixture.root(),
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            1,
        )
        .unwrap();
        fixture.release_response.notify_one();
        fixture.wait_for_worker().await;
        let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
        assert_eq!(stored.rows.len(), 1);
        assert!(current_progress(fixture.root()).running, "checkpoint stays resumable");
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(fixture.calls(), 1, "interrupted backfill waits for release");
        drop(request);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
                if stored.rows.len() == 2 && !current_progress(fixture.root()).running {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("release resumes the interrupted automatic backfill");
        assert_eq!(fixture.calls(), 3);
    }

    #[tokio::test]
    async fn bt165_auto_backfill_refused_resumes_after_release() {
        let _serial = AUTO_TEST.lock().await;
        let fixture = AutoFixture::new(false).await;
        let checkpoint = r#"{"running":true,"total":1,"done":0,"errors":0,"current":"krx:005930","venues":["krx"],"throttle_ms":1,"depth_days":3,"started_at":"","updated_at":"","finished_at":null,"completed":[]}"#;
        let path = progress_path(fixture.root());
        crate::backfill_util::write_atomic(&path, checkpoint).unwrap();
        let request = collection_gate::request_auto_maintenance(
            fixture.root(),
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            1,
        )
        .unwrap();
        resume_investor_backfill(fixture.state.clone());
        assert_eq!(fixture.calls(), 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), checkpoint);
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(fixture.calls(), 0, "refused automatic backfill waits for release");
        drop(request);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let stored = read_kis(fixture.root(), "krx", "005930").unwrap().unwrap();
                if stored.rows.len() == 2 && !current_progress(fixture.root()).running {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("release resumes the refused automatic backfill");
        assert_eq!(fixture.calls(), 2);
    }

    async fn fixture_write(
        root: &str,
        venue: &str,
        code: &str,
        rows: &[InvestorFlowRow],
    ) -> Result<()> {
        write_rows(root, venue, code, rows)
    }
    fn row(
        date: &str,
        close: f64,
        foreign: f64,
        institution: f64,
        individual: f64,
    ) -> InvestorFlowRow {
        InvestorFlowRow {
            date: date.to_string(),
            close,
            sign: "2".to_string(),
            change: 10.0,
            diff_pct: 1.5,
            volume: 1000.0,
            value: 5000.0,
            investors: InvestorBreakdown {
                individual,
                foreign_total: foreign,
                institution_total: institution,
                pension_fund: 7.0,
                other_total: -3.0,
                ..Default::default()
            },
        }
    }

    #[tokio::test]
    async fn merge_write_dedupes_and_reads_back_sorted() {
        let fixture_dir = crate::test_temp::TestTempDir::new("ifs-u18");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.to_str().unwrap();
        write_rows(
            root,
            "krx",
            "005930",
            &[row("20261002", 100., 5., -2., -3.)],
        )
        .unwrap();
        let before = std::fs::read(csv_path(root, "krx", "005930")).unwrap();
        merge_write(root, "krx", "005930", &[row("20261002", 999., 9., 0., 0.)])
            .await
            .unwrap();
        let transition = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        append_kis(root, "krx", "005930", transition, &[])
            .await
            .unwrap();
        let now = NaiveDate::from_ymd_opt(2026, 10, 7).unwrap();
        let rows = vec![
            serde_json::json!({"stck_bsop_date":"20261002","prsn_ntby_tr_pbmn":"9"}),
            serde_json::json!({"stck_bsop_date":"20261006","prsn_ntby_tr_pbmn":"12","etc_orgt_ntby_vol":"3"}),
        ];
        append_kis(root, "krx", "005930", now, &rows).await.unwrap();
        append_kis(
            root,
            "krx",
            "005930",
            now,
            &[serde_json::json!({"stck_bsop_date":"20261006","prsn_ntby_tr_pbmn":"999"})],
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read(csv_path(root, "krx", "005930")).unwrap(),
            before
        );
        let series = read_series(root, "krx", "005930", "20260101", "20261231").unwrap();
        assert_eq!(series["series"][0]["source"], "ls");
        assert_eq!(series["series"][1]["source"], "kis");
        assert_eq!(
            series["series"][1]["rows"]["20261006"]["prsn_ntby_tr_pbmn"],
            "12"
        );
        assert_eq!(series["series"][1]["rows"].as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn delisted_exclusion_blocks_on_demand_investor_reingestion() {
        let fixture_dir = crate::test_temp::TestTempDir::new("ifs-delisted");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let historical = row("20260629", 624.0, 5.0, -2.0, -3.0);
        write_rows(&root, "krx", "008500", std::slice::from_ref(&historical)).unwrap();

        let count = merge_write(
            &root,
            "krx",
            "008500",
            &[row("20260729", 546.0, 9.0, -4.0, -5.0)],
        )
        .await
        .expect("excluded investor merge is a successful no-op");
        assert_eq!(count, 1);
        let rows = read_rows(&root, "krx", "008500");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].date, historical.date);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_roundtrip_preserves_all_fields_including_negatives() {
        let mut r = row("20260101", 3280.0, 387.0, 171.0, -554.0);
        r.sign = "5".to_string();
        r.change = -225.0;
        r.diff_pct = -6.66;
        r.investors.securities = 83.0;
        r.investors.merchant_bank = -1.0;
        r.investors.state_org = 2.0;
        r.investors.foreign_registered = 385.0;
        r.investors.foreign_unregistered = 1.0;
        let parsed = parse_line(format_row(&r).trim_end()).expect("roundtrip");
        assert_eq!(parsed.date, r.date);
        assert_eq!(parsed.sign, "5");
        assert_eq!(parsed.change, -225.0);
        assert_eq!(parsed.diff_pct, -6.66);
        assert_eq!(parsed.investors.individual, -554.0);
        assert_eq!(parsed.investors.securities, 83.0);
        assert_eq!(parsed.investors.merchant_bank, -1.0);
        assert_eq!(parsed.investors.foreign_registered, 385.0);
        assert_eq!(parsed.investors.other_total, -3.0);
        // 잘못된 줄은 버린다.
        assert!(parse_line("garbage,1,2").is_none());
        assert!(
            parse_line("2026010,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21").is_none()
        );
    }

    #[tokio::test]
    async fn venues_are_isolated_on_disk() {
        let fixture_dir = crate::test_temp::TestTempDir::new("ifs-venue");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        fixture_write(
            &root,
            "krx",
            "005930",
            &[row("20260720", 1.0, 10.0, 0.0, 0.0)],
        )
        .await
        .unwrap();
        fixture_write(
            &root,
            "unified",
            "005930",
            &[row("20260720", 1.0, 99.0, 0.0, 0.0)],
        )
        .await
        .unwrap();
        assert_eq!(
            read_rows(&root, "krx", "005930")[0].investors.foreign_total,
            10.0
        );
        assert_eq!(
            read_rows(&root, "unified", "005930")[0]
                .investors
                .foreign_total,
            99.0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }




    #[test]
    fn progress_roundtrip_and_defaults() {
        // 구버전 체크포인트(depth_days 없음)도 파싱돼야 completed 가 보존된다.
        let old = r#"{
            "running": true, "total": 10, "done": 3, "errors": 0, "current": "",
            "venues": ["krx"], "throttle_ms": 200,
            "started_at": "", "updated_at": "", "finished_at": null,
            "completed": ["krx:005930"]
        }"#;
        let p: InvestorBackfillProgress = serde_json::from_str(old).unwrap();
        assert!(p.running);
        assert!(p.completed.contains("krx:005930"));
        assert_eq!(p.depth_days, 0);
    }
}
