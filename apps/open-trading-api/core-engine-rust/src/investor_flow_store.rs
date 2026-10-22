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
use crate::candle_store::{self, normalize_venue};
use crate::ls_rest::{InvestorBreakdown, InvestorFlowRow};
use crate::state::EngineState;

/// Bounded official continuation requests per symbol.
const MAX_WINDOWS: usize = 40;

static RUNNING: AtomicBool = AtomicBool::new(false);
static PROGRESS: Mutex<Option<InvestorBackfillProgress>> = Mutex::new(None);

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

/// 파일 끝쪽만 읽어 마지막 완전한 줄을 얻는다(기본 최신일 스캔용 — 전 종목 full
/// read 를 피한다). 파일이 작으면 그냥 전체를 읽는다.
fn read_last_line(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    const TAIL: u64 = 4096;
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    let mut lines = buf.lines().rev().filter(|l| !l.trim().is_empty());
    let last = lines.next()?.to_string();
    // 잘린 첫 줄 방지: start>0 이면 첫 줄은 불완전할 수 있으나 마지막 줄은 항상
    // 완전하다(파일이 개행 종료 — write_rows 가 매 행 '\n' 을 붙인다).
    Some(last)
}

/// 요청 일자(None=스토어 최신일)의 전 종목 행을 모은다. 반환: (확정된 일자,
/// [(code, row)]). 일자를 지정하면 해당 일자 행이 있는 종목만, 미지정이면 전
/// 종목 마지막 행 중 최댓값 일자를 확정하고 그 일자의 행만 남긴다.
pub fn scan_rows_at(
    data_root: &str,
    venue: &str,
    date: Option<&str>,
) -> (String, Vec<(String, InvestorFlowRow)>) {
    let dir = store_dir(data_root).join(normalize_venue(venue));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (date.unwrap_or_default().to_string(), vec![]);
    };
    let mut rows: Vec<(String, InvestorFlowRow)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(code) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".csv"))
            .map(str::to_string)
        else {
            continue;
        };
        match date {
            Some(d) => {
                // 지정 일자: 파일에서 해당 date 로 시작하는 줄만 파싱.
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let prefix = format!("{d},");
                if let Some(row) = text
                    .lines()
                    .find(|l| l.starts_with(&prefix))
                    .and_then(parse_line)
                {
                    rows.push((code, row));
                }
            }
            None => {
                // 최신일: 꼬리만 읽어 마지막 행 수집 후 전역 최댓값 일자로 확정.
                if let Some(row) = read_last_line(&path).as_deref().and_then(parse_line) {
                    rows.push((code, row));
                }
            }
        }
    }
    let resolved = match date {
        Some(d) => d.to_string(),
        None => rows
            .iter()
            .map(|(_, r)| r.date.clone())
            .max()
            .unwrap_or_default(),
    };
    if date.is_none() {
        rows.retain(|(_, r)| r.date == resolved);
    }
    (resolved, rows)
}

/// 랭킹 주체명 → InvestorBreakdown 필드 값. 별칭(foreign/institution/pension …)
/// 수용, 미지원 주체는 None.
pub fn subject_value(b: &InvestorBreakdown, subject: &str) -> Option<f64> {
    Some(match subject.trim().to_ascii_lowercase().as_str() {
        "individual" | "person" => b.individual,
        "foreign" | "foreign_total" => b.foreign_total,
        "institution" | "institution_total" => b.institution_total,
        "invest_trust" | "trust" => b.invest_trust,
        "pension" | "pension_fund" => b.pension_fund,
        "insurance" => b.insurance,
        "bank" => b.bank,
        "securities" => b.securities,
        "merchant_bank" => b.merchant_bank,
        "other_corp" => b.other_corp,
        "state_org" | "state" => b.state_org,
        "other_total" => b.other_total,
        "private_fund" => b.private_fund,
        "foreign_registered" => b.foreign_registered,
        "foreign_unregistered" => b.foreign_unregistered,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// 백필 / 업데이트 (candle_store::run_backfill / run_update 미러, RUNNING 락 별도)
// ---------------------------------------------------------------------------

fn load_progress(data_root: &str) -> InvestorBackfillProgress {
    crate::backfill_util::load_progress_json(&progress_path(data_root))
}

fn save_progress(data_root: &str, progress: &InvestorBackfillProgress) {
    crate::backfill_util::save_progress_json(&progress_path(data_root), progress);
    *PROGRESS.lock().unwrap() = Some(progress.clone());
}

/// 현재 백필 진행 상태 (메모리 우선, 없으면 on-disk 체크포인트).
pub fn current_progress(data_root: &str) -> InvestorBackfillProgress {
    if let Some(p) = PROGRESS.lock().unwrap().clone() {
        return p;
    }
    load_progress(data_root)
}

pub fn is_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

fn yyyymmdd(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

fn parse_yyyymmdd_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y%m%d").ok()
}

/// KIS pages retain their original fields; gateway enforces the shared key budget.
async fn backfill_symbol(
    state: &EngineState,
    venue: &str,
    code: &str,
    depth_days: i64,
) -> Result<usize> {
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
        return Ok(series.rows.len());
    }
    let market = match normalize_venue(venue) {
        "nxt" => "NX",
        "unified" => "UN",
        _ => "J",
    };
    let mut cont = "";
    let mut oldest_seen = today;
    for _ in 0..MAX_WINDOWS {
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
        let count = append_kis(&state.data_root, venue, code, today, rows).await?;
        let earliest = rows
            .iter()
            .filter_map(|r| r["stck_bsop_date"].as_str().and_then(parse_yyyymmdd_date))
            .min();
        let Some(earliest) = earliest else {
            return Ok(count);
        };
        if earliest <= floor || !matches!(envelope["tr_cont"].as_str(), Some("M" | "F")) {
            return Ok(count);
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
) {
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
            let key = completed_key(venue, &symbol.code);
            if progress.completed.contains(&key) {
                continue;
            }
            progress.current = key.clone();
            progress.updated_at = Utc::now().to_rfc3339();
            save_progress(&state.data_root, &progress);

            match backfill_symbol(&state, venue, &symbol.code, depth_days).await {
                Ok(_) => {
                    progress.completed.insert(key);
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
            tokio::time::sleep(std::time::Duration::from_millis(throttle_ms.max(1))).await;
        }
    }

    progress.running = false;
    progress.current = String::new();
    progress.finished_at = Some(Utc::now().to_rfc3339());
    save_progress(&state.data_root, &progress);
}

/// 전 종목 투자자 흐름 백필을 백그라운드로 시작한다. 이미 돌고 있으면 false.
/// RUNNING 락은 candle 백필과 별도(동시 실행 시 LsAuth::pace() 가 직렬화).
pub fn spawn_investor_backfill(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    depth_days: i64,
) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "investor_backfill");
    crate::backfill_util::spawn_exclusive(
        &RUNNING,
        run_investor_backfill(state, venues, throttle_ms, depth_days),
    )
}

async fn run_investor_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    throttle_ms: u64,
    days: i64,
) {
    let symbols: Vec<_> = candle_store::load_symbols(&state.data_root)
        .into_iter()
        .filter(|s| !candle_store::is_ingestion_excluded(&s.code))
        .collect();
    for venue in &venues {
        for symbol in &symbols {
            if let Err(err) = backfill_symbol(&state, venue, &symbol.code, days).await {
                tracing::warn!(
                    "KIS investor update failed for {venue}/{}: {err}",
                    symbol.code
                );
            }
            tokio::time::sleep(std::time::Duration::from_millis(throttle_ms.max(1))).await;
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
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "investor_update");
    crate::backfill_util::spawn_exclusive(
        &RUNNING,
        run_investor_update(state, venues, throttle_ms, days),
    )
}

/// "HH:MM"(KST) 파싱 — 기본 16:40 (KRX 15:30 마감 + 수급 확정 이후).
/// candle 국장 갱신은 2026-10-22 부터 20:10(KRX 애프터 종료 뒤)이라 그 전에 시작한다.
fn parse_hhmm(s: &str) -> (u32, u32) {
    crate::backfill_util::parse_hhmm_or(s, (16, 40))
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
            tokio::time::sleep(crate::util::wait_until_next_kst_hhmm(hh, mm)).await;
            // 백필이 락을 쥐고 있으면 10분 간격 최대 12시간 재시도(candle 패턴) —
            // 조용히 하루를 건너뛰지 않는다.
            let mut attempts: u32 = 0;
            while !spawn_investor_update(state.clone(), venues.clone(), throttle_ms, days) {
                attempts += 1;
                if attempts >= 72 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(600)).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let dir = std::env::temp_dir().join(format!("ifs-u18-{}", std::process::id()));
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
        let dir = std::env::temp_dir().join(format!("ifs-delisted-{}", std::process::id()));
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
        let dir = std::env::temp_dir().join(format!("ifs-venue-{}", std::process::id()));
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

    #[tokio::test]
    async fn scan_resolves_latest_date_and_explicit_date() {
        let dir = std::env::temp_dir().join(format!("ifs-scan-{}", std::process::id()));
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        fixture_write(
            &root,
            "krx",
            "000001",
            &[
                row("20260716", 1.0, 100.0, 0.0, 0.0),
                row("20260717", 1.0, 50.0, 0.0, 0.0),
            ],
        )
        .await
        .unwrap();
        fixture_write(
            &root,
            "krx",
            "000002",
            &[
                row("20260716", 1.0, -20.0, 0.0, 0.0),
                row("20260717", 1.0, 200.0, 0.0, 0.0),
            ],
        )
        .await
        .unwrap();
        // 거래정지 등으로 최신일 행이 없는 종목은 최신일 랭킹에서 빠진다.
        fixture_write(
            &root,
            "krx",
            "000003",
            &[row("20260710", 1.0, 999.0, 0.0, 0.0)],
        )
        .await
        .unwrap();

        let (latest, rows) = scan_rows_at(&root, "krx", None);
        assert_eq!(latest, "20260717");
        let mut codes: Vec<&str> = rows.iter().map(|(c, _)| c.as_str()).collect();
        codes.sort();
        assert_eq!(codes, vec!["000001", "000002"]);

        let (d, rows) = scan_rows_at(&root, "krx", Some("20260716"));
        assert_eq!(d, "20260716");
        assert_eq!(rows.len(), 2); // 000003 은 20260716 행이 없음
        let mut codes: Vec<&str> = rows.iter().map(|(c, _)| c.as_str()).collect();
        codes.sort();
        assert_eq!(codes, vec!["000001", "000002"]);
        // 빈 venue → 빈 결과.
        let (_, empty) = scan_rows_at(&root, "nxt", None);
        assert!(empty.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subject_value_maps_aliases() {
        let b = InvestorBreakdown {
            individual: 1.0,
            foreign_total: 2.0,
            institution_total: 3.0,
            pension_fund: 4.0,
            invest_trust: 5.0,
            other_total: 6.0,
            ..Default::default()
        };
        assert_eq!(subject_value(&b, "foreign"), Some(2.0));
        assert_eq!(subject_value(&b, "Foreign_Total"), Some(2.0));
        assert_eq!(subject_value(&b, "institution"), Some(3.0));
        assert_eq!(subject_value(&b, "pension"), Some(4.0));
        assert_eq!(subject_value(&b, "trust"), Some(5.0));
        assert_eq!(subject_value(&b, "individual"), Some(1.0));
        assert_eq!(subject_value(&b, "other_total"), Some(6.0));
        assert_eq!(subject_value(&b, "nope"), None);
    }

    #[test]
    fn ranking_sort_desc_and_asc_by_subject() {
        // net(순매수 상위) = 내림차순, sell(순매도 상위) = 오름차순 정렬 계약.
        let mut entries = vec![
            ("A".to_string(), row("20260717", 1.0, 50.0, 0.0, 0.0)),
            ("B".to_string(), row("20260717", 1.0, -70.0, 0.0, 0.0)),
            ("C".to_string(), row("20260717", 1.0, 200.0, 0.0, 0.0)),
        ];
        entries.sort_by(|a, b| {
            let va = subject_value(&a.1.investors, "foreign").unwrap_or(0.0);
            let vb = subject_value(&b.1.investors, "foreign").unwrap_or(0.0);
            vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal)
        });
        let desc: Vec<&str> = entries.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(desc, vec!["C", "A", "B"]);
        entries.reverse();
        let asc: Vec<&str> = entries.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(asc, vec!["B", "A", "C"]);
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
