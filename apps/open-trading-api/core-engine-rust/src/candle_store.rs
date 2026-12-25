//! M2: runtime-selected ledger admission precedes quarantine/proof/staging and CSV locks.
//! Passing a fresh lease from inside a CSV critical section was rejected.
//! Collection uses requested dates; N2 calendar decisions remain diagnostic.
//! Frozen campaign tasks and N1 eligibility hashes survive
//! restart; rebuilding their denominator from a refreshed master was rejected.
//! N7-D retains row provenance through locked WAL merges and immutable proofs.
//! Pre-merging old Candle values into a fresh batch was rejected because that
//! would falsely attribute legacy history to the newest provider response.
//! P0: daily timestamps normalize on read/merge; repeating the historical full
//! store heal at startup was rejected because it blocked the listener on CSV I/O.
//! N7-D: Readers accept legacy six-column and v2 ten-column rows before writer
//! rollout; dropping v2 rows would silently turn valid history into store misses.
//! Persistent OHLCV candle store + slow backfill loader.
//!
//! Daily / weekly / monthly / yearly bars for every KOSPI/KOSDAQ symbol are
//! fetched from KIS FHKST03010100 and written
//! to per-(venue, period, code) CSV files under `{data_root}/candle-store/`, so
//! strategy evaluation — especially universe scans — can read history from disk
//! without any request-time broker fallback.
//!
//! Venue dimension (2026-06-29): bars are stored separately per trading venue —
//! `krx` (KRX 정규장, FID_COND_MRKT_DIV_CODE "J"), `nxt` (넥스트레이드 ATS, "NX",
//! data only since 2025-03), and on-demand `unified` (KRX+NXT, "UN"). KRX and NXT
//! carry distinct close/volume, so consumers (backtester, charts) can pick a venue.
//! Layout: `candle-store/{venue}/{period}/{code}.csv`. Legacy `candle-store/{period}/`
//! data is auto-migrated to `candle-store/krx/{period}/` on startup.
//!
//! The data lives in the mounted volume (gitignored); only this pipeline is in
//! git. U10 preserves stored LS minute rows; new 1m rows use the existing
//! KIS FHKST03010230 page collector. Other direct minute periods remain unsupported.
//!
//! N0 결론(2026-09-04): D는 UTC 자정 일자, W/M/Y는 각각 ISO 주·월·년
//! 논리 버킷당 1행을 저장 규약으로 고정한다. 전수조사에서 같은 주의 월요일
//! 0거래 라벨과 금요일 라벨이 공존한 실패가 확인됐고, ts-upsert만으로는
//! 다음 갱신에서 재유입된다. 따라서 버킷 내 가장 느진 소스 라벨을 보존한다.
//! OHLCV 합성·앞 라벨 우선은 거래소 원본이 아닌 값을 만들거나 마감 라벨을
//! 버리므로 기각했다.
//! N7-C 결론(2026-09-05): incremental cursor는 실행 정산(`settled`)을 나타내고
//! 데이터 완전성(`coverage_complete`)과 분리한다. 한 좌표 실패에서 전체를 멈춰
//! 같은 key에 고정하는 방식은 영구 오염 종목 하나가 유니버스를 세우므로 기각했다.
//! 실패는 `_update.json`의 좌표 상태·증거·dedup 경보에 먼저 내구화하고
//! KIS 단일 공급원의 제한된 재시도 뒤 다음 좌표로 간다.
//! 인증·설정 같은 공급자 전역 장애만 breaker로 미전송 좌표를 보존한다. 마스터와
//! NXT 로스터 부재를 빈 유니버스로 접어 `finished`로 만드는 방식도 기각했다.
//! 재기동이 영속 `next_retry_at` 대기와 공급자별 시도 상한을 우회하는 방식도
//! 같은 좌표의 실제 호출 수를 숨기므로 기각했다.
//! N1 E 결론: 증분 호출은 D와 실제 마감 경계의 W/M/Y만 만들고, NXT는 최신
//! 로스터와 현행 KR master의 교집합만 쓴다. 과거 로스터·기존 파일 존재를 현행
//! 가입 증거로 재사용하는 방식은 상장폐지 뒤 호출과 허위 행을 만들므로 기각했다.

pub(crate) mod period_completion;
use period_completion::PeriodCompletion;
pub(crate) mod today;
#[cfg(test)]
thread_local! { static U11_READ_COST: std::cell::Cell<(usize,usize)> = const { std::cell::Cell::new((0,0)) }; }
#[cfg(test)]
pub(crate) fn u11_take_read_cost() -> (usize, usize) {
    U11_READ_COST.with(|c| c.replace((0, 0)))
}

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use anyhow::{anyhow, Context, Result};
#[cfg(test)]
use chrono::TimeZone;
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backfill_util::FETCH_TIMEOUT_DEEP;
use crate::candle::Candle;
use crate::master::Symbol;
use crate::state::EngineState;

/// Periods we persist (daily/weekly/monthly/yearly).
pub const PERIODS: [&str; 4] = ["D", "W", "M", "Y"];
/// KRX가 상장폐지 뒤 같은 코드를 다른 성격의 시세로 다시 보내는 것으로 실측된 종목.
///
/// 이 목록은 과거 파일을 지우는 목록이 아니다. 읽기와 백테스트에는 상폐 전 이력을
/// 그대로 남기고, 백필·증분·온디맨드 되쓰기만 막는다. `008500`은 KRX 마지막 거래일이
/// 2026-06-29이고 2026-07-03 명단부터 사라졌지만 LS가 2026-07-29부터 같은 코드로
/// 비KRX 성격의 봉을 다시 보냈다. 새 상장으로 코드가 정식 재사용됐음을 KRX 원장으로
/// 확인하기 전에는 이 항목을 제거하지 않는다.
const INGESTION_EXCLUDED_SYMBOLS: [&str; 1] = ["008500"];
/// Earliest date we walk back to (005930 daily was observed back to 1985). NXT only
/// has data since 2025-03 so its pagination naturally stops early (empty responses).
pub(crate) const FLOOR_DATE: &str = "19850101";

/// Backfill walk floor. Production always walks to `FLOOR_DATE`; tests may shorten
/// the walk per data root so a leg ends after a page or two (BT #143).
#[cfg(not(test))]
fn backfill_floor_date(_data_root: &str) -> std::borrow::Cow<'static, str> {
    std::borrow::Cow::Borrowed(FLOOR_DATE)
}
#[cfg(test)]
static TEST_BACKFILL_FLOOR_DATES: std::sync::OnceLock<Mutex<HashMap<String, String>>> =
    std::sync::OnceLock::new();
#[cfg(test)]
fn backfill_floor_date(data_root: &str) -> std::borrow::Cow<'static, str> {
    let overridden = TEST_BACKFILL_FLOOR_DATES
        .get()
        .and_then(|m| m.lock().unwrap().get(data_root).cloned());
    match overridden {
        Some(date) => std::borrow::Cow::Owned(date),
        None => std::borrow::Cow::Borrowed(FLOOR_DATE),
    }
}
#[cfg(test)]
struct TestBackfillFloorGuard(String);
#[cfg(test)]
impl TestBackfillFloorGuard {
    fn set(data_root: &str, floor: String) -> Self {
        TEST_BACKFILL_FLOOR_DATES
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .insert(data_root.to_owned(), floor);
        Self(data_root.to_owned())
    }
}
#[cfg(test)]
impl Drop for TestBackfillFloorGuard {
    fn drop(&mut self) {
        if let Some(m) = TEST_BACKFILL_FLOOR_DATES.get() {
            m.lock().unwrap().remove(&self.0);
        }
    }
}

/// BACKFILL-vs-BACKFILL mutual exclusion ONLY. The daily updater no longer
/// consults or holds this lock (it used to share it, so a hung multi-week
/// backfill starved the updater into a frozen store — the 2026-07-10 incident);
/// same-file safety between a running backfill and the updater comes from the
/// per-file locks in `merge_write` (see `FILE_LOCKS`).
static RUNNING: AtomicBool = AtomicBool::new(false);
static PROGRESS: Mutex<Option<(String, BackfillProgress)>> = Mutex::new(None);
#[cfg(test)]
pub(crate) fn reset_progress_cache_for_tests() {
    *PROGRESS.lock().unwrap() = None;
}
/// Incremental-update-vs-incremental-update mutual exclusion. This stays separate
/// from [`RUNNING`]: a deep backfill must never starve the daily updater again,
/// while two daily/manual update runs must not race one resume cursor.
static UPDATE_RUNNING: AtomicBool = AtomicBool::new(false);
/// KR-FIRE-LOSS: (data root, venue) -> KST fire date whose scheduled update
/// finished. Only the scheduled run writes it, after admission, when it ended
/// with any stop but collectors_paused and covered the full scheduled periods.
/// Manual or narrower runs never touch it. Not an execution lock.
static SCHEDULED_DONE: Mutex<BTreeMap<(String, String), NaiveDate>> = Mutex::new(BTreeMap::new());

fn scheduled_done(data_root: &str, venue: &str, date: NaiveDate) -> bool {
    let key = (data_root.to_string(), normalize_venue(venue).to_string());
    SCHEDULED_DONE.lock().unwrap().get(&key) == Some(&date)
}

fn mark_scheduled_done(data_root: &str, venue: &str, date: NaiveDate) {
    let key = (data_root.to_string(), normalize_venue(venue).to_string());
    SCHEDULED_DONE.lock().unwrap().insert(key, date);
}

/// BT #131: lane name of the shared update-run lease (`backfill_util`).
const UPDATE_LANE: &str = "kr";

/// A pending takeover/yield request for the running KR update, as `stopped_because`.
fn update_yield_reason(root: &str) -> Option<&'static str> {
    crate::backfill_util::is_yield_requested(UPDATE_LANE, root).map(|reason| reason.stopped_because())
}

/// BT #68: `stopped_because` text of a cooperative same-day venue merge yield.
const SAME_DAY_MERGE_YIELD_REASON: &str = "yielded:same_day_merge";

/// A cooperative yield that keeps queued work pending (an overdue takeover or
/// a same-day venue merge), never a settled completion.
fn is_yield_stop(stopped_because: &str) -> bool {
    stopped_because.starts_with("superseded")
        || stopped_because == SAME_DAY_MERGE_YIELD_REASON
}

pub(crate) mod collection_gate;
pub(crate) mod common_engine;
pub(crate) mod operator_common;
pub(crate) mod halt;
pub(crate) mod kis_pages;
pub(crate) mod period_reset;
pub(crate) mod kis_reimport;
pub(crate) mod basis_reimport;
mod parallel_update;

const GENERATION_BUSY_RETRY_MS: [u64; 3] = [25, 100, 400];

/// Admission is before any coordinate write. Waiting here does not spend an LS/KIS
/// attempt or repeat a provider request. Other store errors retain their old path.
async fn runtime_write_after_contention(
    data_root: &str,
) -> crate::series_ledger_store::Result<crate::series_ledger_store::RuntimeWritePermit> {
    crate::series_ledger_store::runtime_write_after_contention(data_root).await
}

// Mirrors `candle_wal::COLLECTION_INTENT` (owned by a file outside this
// worktree's scope) so a `spawn_blocking` closure can restore the collection
// intent task-local before calling the WAL merge.
tokio::task_local! { static COLLECTION_INTENT_MIRROR: String; }

pub(super) async fn with_collection_scope<T>(
    intent: String,
    future: impl Future<Output = T>,
) -> T {
    COLLECTION_INTENT_MIRROR
        .scope(
            intent.clone(),
            crate::candle_wal::collection_scope(intent, future),
        )
        .await
}

fn current_collection_intent() -> Option<String> {
    COLLECTION_INTENT_MIRROR.try_with(Clone::clone).ok()
}

pub(crate) fn manual_retry_preflight(
    state: &EngineState,
    descriptor: &crate::ingestion_coordinates::RetryDescriptor,
) -> Result<Option<String>> {
    let _maintenance_writer = collection_gate::writer(&state.data_root)?;
    anyhow::ensure!(!UPDATE_RUNNING.load(Ordering::SeqCst), "already_running");
    anyhow::ensure!(
        !state.gateway_internal_url.is_empty(),
        "provider_unavailable"
    );
    let _storage = crate::series_ledger_store::runtime_write(&state.data_root)
        .map_err(|_| anyhow!("storage_unavailable"))?;
    if descriptor.execution_state == "kis_queued" || descriptor.attempts_ls >= 3 {
        anyhow::ensure!(descriptor.attempts_kis < 3, "attempts_exhausted");
    }
    Ok(None)
}

pub(crate) async fn manual_retry_one(
    state: Arc<EngineState>,
    descriptor: &crate::ingestion_coordinates::RetryDescriptor,
    retry_id: &str,
) -> Result<crate::coordinate_retry::NativeRetryOutcome> {
    period_reset::check_ready(&state.data_root, &format!("candle-store/{}/{}/{}.csv", descriptor.venue, descriptor.timeframe, descriptor.symbol))?;
    let _maintenance_writer = collection_gate::writer(&state.data_root)?;
    UPDATE_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| anyhow!("already_running"))?;
    let _guard = crate::backfill_util::AtomicFlagGuard::new(&UPDATE_RUNNING);
    let _regular = crate::backfill_util::RegularUpdateMark::new("kr", &state.data_root);
    let fresh = crate::ingestion_coordinates::resolve_current_retry(
        &state.data_root,
        &descriptor.owner,
        &descriptor.campaign,
        &descriptor.coordinate_id,
        &descriptor.revision,
    )
    .map_err(|failure| anyhow!(failure.1))?;
    let mut progress = parallel_update::load(&state.data_root)?;
    anyhow::ensure!(
        progress.campaign_id == fresh.campaign && progress.frozen_work_ref.len() == 64,
        "coordinate_changed"
    );
    let tasks: Vec<UpdateTask> =
        crate::candle_due::thaw_work(&state.data_root, &progress.frozen_work_ref)?;
    let task = tasks
        .iter()
        .find(|task| {
            task.venue == fresh.venue && task.code == fresh.symbol && task.period == fresh.timeframe
        })
        .cloned()
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    let prefix = if progress.next_key.is_empty() {
        progress.done.min(tasks.len())
    } else {
        update_resume_index(&tasks, &progress.next_key)
    };
    parallel_update::migrate(&mut progress, &tasks, prefix);
    if minute_ncnt(&task.period).is_some() {
        anyhow::ensure!(!collection_gate::paused(&state.data_root)
            && kr_minute_leg_admitted(&state.data_root, &task.venue, &task.code, &task.period),
            MinuteCollectionUnavailable);
    }
    let native = coordinate_id(&progress, &task);
    anyhow::ensure!(native == fresh.native_key, "coordinate_changed");
    let coordinate = progress
        .coordinates
        .get_mut(&native)
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    anyhow::ensure!(
        coordinate
            .manual_retry_id
            .as_deref()
            .is_none_or(|value| value == retry_id),
        "already_running"
    );
    if coordinate.coverage_state == UpdateCoverageState::TargetRemoved {
        coordinate.coverage_state = UpdateCoverageState::MissingRetryable;
    }
    if coordinate.manual_retry_id.is_none() {
        coordinate.manual_retry_id = Some(retry_id.to_string());
        // U5: preserve the existing 25-call envelope, assigned to the sole supplier.
        coordinate.manual_retry_ls_remaining = Some(0);
        coordinate.manual_retry_kis_remaining = Some(25);
        coordinate.kis_pages = None;
        coordinate.manual_retry_total_remaining = Some(25);
    }
    save_update_progress_async(&state.data_root, &progress).await?; // fsync native binding before attempt intent
    let mut executor = ProductionUpdateExecutor {
        state: &state,
        allow_rebase: false,
        max_physical_attempts: None,
    };
    let timing = UpdateTiming {
        transient_retry: [
            std::time::Duration::from_secs(60),
            std::time::Duration::from_secs(300),
        ],
        deterministic_retry: std::time::Duration::from_secs(60),
        throttle: std::time::Duration::ZERO,
        window: None,
        manual: true,
    };
    let disposition = run_one_update_task(
        &state.data_root,
        &mut progress,
        &task,
        &mut executor,
        &timing,
        std::time::Instant::now(),
    )
    .await;
    parallel_update::project(&mut progress, &tasks);
    let disposition = disposition?;
    let terminal = progress.coordinates.get(&native).is_some_and(|coordinate| {
        coordinate.coverage_state.is_complete()
            || !matches!(disposition, TaskDisposition::WindowDeferred)
    });
    if terminal {
        if let Some(coordinate) = progress.coordinates.get_mut(&native) {
            coordinate.last_manual_retry_id = coordinate.manual_retry_id.take();
        }
    }
    save_update_progress_async(&state.data_root, &progress).await?;
    if matches!(disposition, TaskDisposition::WindowDeferred)
        && collection_gate::is_shutting_down(&state.data_root)
    {
        return Err(collection_gate::ShuttingDown.into());
    }
    let coordinate = progress
        .coordinates
        .get(&native)
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    // 레그 직전 판정으로 빠진 좌표는 받은 것이 아니다 — 정산으로 보고하지 않는다.
    let removed = coordinate.coverage_state == UpdateCoverageState::TargetRemoved;
    let complete = coordinate.coverage_state.is_complete() && !removed;
    let reason = if complete {
        None
    } else if removed {
        Some("not_collection_target".into())
    } else if coordinate.last_error_class == "requires_rebase" {
        Some("requires_rebase".into())
    } else if matches!(disposition, TaskDisposition::WindowDeferred) {
        Some("safety_window_unavailable".into())
    } else if matches!(
        coordinate.coverage_state,
        UpdateCoverageState::FallbackUnsupported
    ) {
        Some("fallback_unsupported".into())
    } else {
        Some("attempts_exhausted".into())
    };
    let state_name = if complete {
        "settled"
    } else if matches!(disposition, TaskDisposition::WindowDeferred) {
        "waiting"
    } else {
        "rejected"
    };
    let native_ref = format!(
        "native1:{}",
        crate::util::sha256_hex(&serde_json::to_vec(coordinate)?)
    );
    Ok(crate::coordinate_retry::NativeRetryOutcome {
        state: state_name.into(),
        reason,
        not_before: coordinate.next_retry_at.clone(),
        attempts_ls: u64::from(coordinate.ls_attempts),
        attempts_kis: u64::from(coordinate.kis_attempts),
        native_outcome_ref: Some(native_ref),
    })
}

// Per-file write locks, per-call fetch timeouts (FETCH_TIMEOUT_*/timed_fetch)
// and the atomic write-then-rename now live in `crate::backfill_util`, shared
// with the investor-flow store so its crawl has the same hardening.

/// Normalize a venue string to one of krx|nxt|unified (default krx).
pub fn normalize_venue(venue: &str) -> &'static str {
    match venue.trim().to_lowercase().as_str() {
        "nxt" | "nx" => "nxt",
        "unified" | "un" | "통합" => "unified",
        _ => "krx",
    }
}

/// Map a venue to the LS 통합차트 `exchgubun` (K:KRX / N:NXT / U:통합). Used by the
/// unified-chart TRs (t8451 일주월년 / t8452 N분) so KRX and NXT come from LS.
pub fn ls_exchgubun_for_venue(venue: &str) -> &'static str {
    match normalize_venue(venue) {
        "nxt" => "N",
        "unified" => "U",
        _ => "K",
    }
}

/// Parse a comma-separated venue list, normalized + deduped. Empty input → krx.
pub fn parse_venues(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let v = normalize_venue(part);
        if !part.trim().is_empty() && !out.iter().any(|x| x == v) {
            out.push(v.to_string());
        }
    }
    if out.is_empty() {
        out.push("krx".to_string());
    }
    out
}

/// Venues the daily incremental updater keeps fresh (env CANDLE_UPDATE_VENUES,
/// default "krx,nxt").
pub fn default_update_venues() -> Vec<String> {
    parse_venues(&std::env::var("CANDLE_UPDATE_VENUES").unwrap_or_else(|_| "krx,nxt".to_string()))
}

/// 과거 이력은 보존하되 새 스토어 쓰기를 금지한 종목인가.
pub(crate) fn is_ingestion_excluded(code: &str) -> bool {
    INGESTION_EXCLUDED_SYMBOLS.contains(&code.trim())
}

/// Parse a minute period token ("15m","5m",…) → interval minutes, or None when the
/// token is not a minute period (so daily "D"/"W"/"M"/"Y"/"1mo" stay daily).
pub fn minute_ncnt(period: &str) -> Option<u32> {
    period
        .trim()
        .to_lowercase()
        .strip_suffix('m')
        .and_then(|d| d.parse::<u32>().ok())
        .filter(|n| *n > 0)
}

/// Minute periods persisted alongside D/W/M/Y (env `CANDLE_MINUTE_PERIODS`, default
/// "1m", the direct KIS source). Stored under `candle-store/{venue}/{period}/{code}.csv` exactly like
/// daily so KRX/NXT stay separated. Sourced from LS integrated chart `t8452`.
pub fn minute_periods() -> Vec<String> {
    let raw = std::env::var("CANDLE_MINUTE_PERIODS").unwrap_or_else(|_| "1m".to_string());
    let out: Vec<String> = raw
        .split(',')
        .filter_map(|p| minute_ncnt(p).map(|n| format!("{n}m")))
        .collect();
    if out.is_empty() {
        vec!["1m".to_string()]
    } else {
        out
    }
}

/// Normalize a `periods` query arg into stored period codes. Daily → uppercase
/// D/W/M/Y; minute → lowercase "Nm". Empty/None → D/W/M/Y + configured minute.
pub fn parse_periods_arg(raw: Option<&str>) -> Vec<String> {
    if let Some(raw) = raw.filter(|value| !value.trim().is_empty()) {
        return raw
            .split(',')
            .filter_map(|tok| {
                let t = tok.trim();
                if let Some(n) = minute_ncnt(t) {
                    Some(format!("{n}m"))
                } else if PERIODS.contains(&t.to_uppercase().as_str()) {
                    Some(t.to_uppercase())
                } else {
                    None
                }
            })
            .collect();
    }
    let mut out: Vec<String> = PERIODS.iter().map(|p| p.to_string()).collect();
    out.extend(minute_periods());
    out
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct BackfillProgress {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    pub errors: usize,
    pub current: String,
    pub periods: Vec<String>,
    #[serde(default)]
    pub venues: Vec<String>,
    pub throttle_ms: u64,
    pub started_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    /// "venue:code:period" entries already backfilled (for resume).
    #[serde(default)]
    pub completed: HashSet<String>,
    /// Minute keys whose backfill ended in a TRUSTED Ok: fetch_minute_chart only
    /// returns Ok at the genuine end of history or on genuine-empty, so these keys
    /// survive the depth re-queue across runs. Without this, genuinely short
    /// (recently listed) or genuinely empty (NXT-unlisted) symbols sit below the
    /// plausibility threshold forever and get re-fetched every single run.
    #[serde(default)]
    pub minute_settled: HashSet<String>,
    /// BT #68: the run stopped because collectors were paused, not because it
    /// finished. The scheduler resumes it once collection is allowed again.
    #[serde(default)]
    pub paused_resume_pending: bool,
    /// BT #144: a transient startup failure (GenerationBusy/parser occupied) is
    /// waiting for a bounded resumer retry. Stays true while a retry run is in
    /// flight; cleared on successful startup, non-transient failure, or cap.
    #[serde(default)]
    pub startup_retry_pending: bool,
    /// BT #144: retries already scheduled for the current startup failure window.
    #[serde(default)]
    pub startup_retry_attempts: u32,
    /// BT #144: KST RFC3339 time of the next scheduled startup retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_retry_next_at: Option<String>,
    /// BT #121: the newest failed leg ("coordinate: reason"), visible through the
    /// API and `_progress.json` instead of only a bare `errors` counter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// BT #121: the newest `BACKFILL_RECENT_ERRORS` failed legs, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_errors: Vec<String>,
    /// BT #160: per-coordinate basis holds from backfill legs. Serialized with
    /// the same UpdateCoordinateState/BasisChange shape as update basis_markers
    /// so #150 list/warnings and reconcile_active read it without a new format.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub basis_markers: BTreeMap<String, UpdateCoordinateState>,
}

/// BT #121: one definition of the backfill pacing. KIS spacing is enforced by the
/// shared `collection_gate` slots and the provider limit, so no extra sleep is
/// added by default; callers may still ask for a pause up to five seconds.
pub(crate) const DEFAULT_BACKFILL_THROTTLE_MS: u64 = 0;
const LEGACY_BACKFILL_THROTTLE_MS: u64 = 400;
const BACKFILL_RECENT_ERRORS: usize = 32;

pub(crate) fn normalize_backfill_throttle_ms(requested: Option<u64>) -> u64 {
    requested.unwrap_or(DEFAULT_BACKFILL_THROTTLE_MS).clamp(0, 5000)
}

/// A checkpoint saved by the old build carries its hard-coded default (400).
/// Resuming must not drag that floor forward; any other saved value is kept.
pub(crate) fn resumed_backfill_throttle_ms(saved: u64) -> u64 {
    if saved == LEGACY_BACKFILL_THROTTLE_MS {
        DEFAULT_BACKFILL_THROTTLE_MS
    } else {
        normalize_backfill_throttle_ms(Some(saved))
    }
}

/// Incremental updater checkpoint, deliberately separate from `_progress.json`.
///
/// `next_key` is the first sorted `venue:code:period` task not yet settled. A
/// coordinate may settle with incomplete coverage, so `done`/`next_key` are never
/// interpreted as data completeness. A crash can repeat one idempotent merge; it
/// cannot skip an unwritten task.
/// BT #158 r4: origin of a campaign started by a scheduled fire. Manual and
/// legacy campaigns leave this absent so a breaker auto-resume never completes
/// a scheduled fire on their behalf.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduledFireOrigin {
    pub venue: String,
    pub fire_date: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateProgress {
    pub running: bool,
    pub target_date: String,
    pub total: usize,
    pub done: usize,
    pub errors: usize,
    pub current: String,
    pub next_key: String,
    pub periods: Vec<String>,
    pub venues: Vec<String>,
    pub throttle_ms: u64,
    pub started_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    /// Coverage gaps or work deferred by a breaker/window remain retryable in a
    /// future safe campaign. Only `running=true` resumes the same crash-interrupted
    /// campaign; this flag never pins a settled campaign to one failed key.
    pub retry_pending: bool,
    /// BT #158: finite breaker backoff state, exposed in the status API.
    #[serde(default)]
    pub breaker_retry_count: u32,
    #[serde(default)]
    pub breaker_next_retry_at: Option<String>,
    /// BT #158: settled provisional coordinates requeued in this campaign.
    #[serde(default)]
    pub requeued_provisional_count: usize,
    /// BT #158 r4: scheduled venue/fire date that created this campaign.
    #[serde(default)]
    pub scheduled_fire: Option<ScheduledFireOrigin>,
    pub stopped_because: String,
    /// BT #164: start-stage failure reason visible through the update status API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub failures: BTreeMap<String, UpdateFailure>,
    /// Stable identity for one scheduled/manual campaign. A process restart keeps
    /// it; the next scheduled run creates a fresh alert-dedup scope.
    pub campaign_id: String,
    pub coordinate_checkpoint: bool,
    /// Last coordinate record included in this snapshot (legacy defaults to 0).
    pub coordinate_revision: u64,
    /// `done == total` means every planned coordinate reached an execution terminal
    /// state. It deliberately says nothing about whether every candle exists.
    pub execution_settled: bool,
    /// True only when every expected coordinate has a complete data result and no
    /// universe/roster scope is blocked.
    pub coverage_complete: bool,
    pub settled_count: usize,
    pub unresolved_count: usize,
    pub isolated_count: usize,
    pub execution_counts: BTreeMap<String, usize>,
    pub coverage_counts: BTreeMap<String, usize>,
    pub fallback_counts: BTreeMap<String, usize>,
    /// KH-1 range traversal is separate from target coverage.
    pub kis_range_counts: BTreeMap<String, usize>,
    pub kis_calls_used: u64,
    pub kis_calls_remaining: u64,
    /// MK-2 materializes every frozen coordinate; counts and the contiguous
    /// cursor are projections. Legacy sequential checkpoints are migrated once.
    pub coordinates: BTreeMap<String, UpdateCoordinateState>,
    pub scope_blocks: BTreeMap<String, UpdateScopeBlock>,
    #[serde(default)]
    pub calendar_wait: BTreeMap<String, CalendarWait>,
    pub alerts: BTreeMap<String, UpdateAlert>,
    pub summary_alert: Option<UpdateAlert>,
    pub halt: Option<halt::Snapshot>,
    pub halt_summary: BTreeMap<String, usize>,
    pub universe_proof_id: String,
    pub roster_proof_ids: BTreeMap<String, String>,
    pub boundary_plans: BTreeMap<String, crate::candle_due::BoundaryPlan>,
    /// CAL-0c: per normalized venue, the trading date whose D (and minute)
    /// coordinates this campaign plans. `target_date` stays the campaign's KST
    /// evaluation date (W/M/Y, calendar-wait marker, manual window); D is never
    /// targeted at a closed or unconfirmed date. Absent in legacy checkpoints.
    pub daily_targets: BTreeMap<String, DailyTarget>,
    /// CAL-0c: per `venue:period` (D and minute only), the latest D target a
    /// completed campaign actually processed, bound to the frozen universe/roster
    /// proofs, with the symbols whose coverage is still incomplete. Carried across
    /// campaigns; a catch-up for the same target reruns only `pending` symbols
    /// and a different universe/roster or a newer target reruns everything.
    pub daily_coverage: BTreeMap<String, DailyCoverage>,
    /// CAL-0h: exhausted closed W/M/Y bucket sets, carried across campaigns.
    /// These remain gaps; only new bucket/store evidence reopens their budget.
    pub period_exhausted: BTreeMap<String, period_completion::PeriodExhaustion>,
    /// BT #150 B2: active basis/receiving markers carried across KR campaigns.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub basis_markers: BTreeMap<String, UpdateCoordinateState>,
    /// D544: scheduled automatic update skipped D/1m for a venue because its
    /// BoundaryPlan proved the target date confirmed/rule closed. Manual,
    /// backfill, resume, uncertain verdicts, storage and W/M/Y never skip.
    #[serde(default)]
    pub skipped_closed_days: Vec<ClosedDaySkip>,
    pub denominator: Option<crate::candle_due::Denominator>,
    pub frozen_work_ref: String,
    #[serde(skip)]
    frozen_tasks: Vec<UpdateTask>,
}

/// D544: one venue's scheduled confirmed-closed-day D/1m skip record.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ClosedDaySkip {
    pub venue: String,
    pub date: String,
    pub periods: Vec<String>,
    pub reason: String,
    pub proof: ClosedDayProof,
}

/// Compact calendar proof exposed with a D544 skip.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ClosedDayProof {
    pub proof_id: String,
    pub candle_slot_contract_sha256: String,
    pub provider_fixture_sha256: String,
    pub dates: Vec<String>,
    pub date_proof_ids: Vec<String>,
}

impl ClosedDayProof {
    fn from_evidence(proof: &crate::candle_expectations::CalendarEvidence) -> Self {
        Self {
            proof_id: proof.proof_id.clone(),
            candle_slot_contract_sha256: proof.candle_slot_contract_sha256.clone(),
            provider_fixture_sha256: proof.provider_fixture_sha256.clone(),
            dates: proof.dates.iter().map(|d| d.date.to_string()).collect(),
            date_proof_ids: proof.dates.iter().map(|d| d.proof_id.clone()).collect(),
        }
    }
}

const SCHEDULED_CONFIRMED_CLOSED_DAY_REASON: &str = "scheduled_confirmed_closed_day";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CalendarWait {
    pub since_target_date: String,
    pub open_days: u32,
}

/// Requested daily-family target for one venue.
/// The request date and its calendar diagnostic; neither changes collection admission.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DailyTarget {
    pub date: String,
    pub basis: String,
    pub today: String,
}

/// CAL-0c F01: what a completed campaign proved for one `venue:period` target.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DailyCoverage {
    pub date: String,
    pub universe_proof_id: String,
    pub roster_proof_id: String,
    /// Planned symbols whose target is not proven stored (coordinate incomplete,
    /// or the target date row is absent from the store after a "successful"
    /// response). A catch-up of the same target reruns exactly these.
    pub pending: BTreeSet<String>,
    /// CAL-0c 수리 2: consecutive campaigns in which a symbol missed this
    /// target. Bounded by `DAILY_TARGET_MAX_MISSES`.
    pub misses: BTreeMap<String, u32>,
    /// Symbols that missed the target `DAILY_TARGET_MAX_MISSES` times (e.g. a
    /// halted symbol): no longer rerun for this target, never credited covered.
    pub exhausted: BTreeSet<String>,
}

/// CAL-0c 수리 2: a target-row miss is retried by at most this many campaigns of
/// the same target (the scheduler runs one per day), then parked in `exhausted`.
/// A newer target starts a fresh record, so the cost cannot accumulate.
const DAILY_TARGET_MAX_MISSES: u32 = 3;

/// CAL-0c 수리 2: the store (not the request result) proves the target: D needs
/// the target-date row, minute needs a bar on the target KST date. LS and KIS
/// share this check because it reads what `merge_write` actually committed.
fn stored_target_row(data_root: &str, task: &UpdateTask, target: &str) -> bool {
    if let Some(plan) = &task.catch_up {
        return plan.stored(data_root, task);
    }
    let Some(target) = parse_target_date(target) else {
        return false;
    };
    let minute = minute_ncnt(&task.period).is_some();
    let kst = crate::util::kst_offset();
    let day = |candle: &Candle| {
        chrono::DateTime::from_timestamp(candle.ts, 0).map(|at| {
            if minute {
                at.with_timezone(&kst).date_naive()
            } else {
                at.date_naive()
            }
        })
    };
    let tail_rows = if minute { 4096 } else { 64 };
    let tail = read_candles_tail(data_root, &task.venue, &task.period, &task.code, tail_rows)
        .unwrap_or_default();
    if tail.iter().any(|c| day(c) == Some(target)) {
        return true;
    }
    // Only a tail that starts after the target can hide it.
    if tail.len() >= tail_rows && tail.first().and_then(day).is_some_and(|d| d > target) {
        return read_candles(data_root, &task.venue, &task.period, &task.code)
            .iter()
            .any(|c| day(c) == Some(target));
    }
    false
}

/// BT #158: read only the recent canonical rows with their provenance.
fn read_row_tail(path: &Path, max_rows: usize) -> Vec<crate::candle_csv::Row> {
    use std::io::{Read, Seek, SeekFrom};
    if max_rows == 0 || !crate::candle_wal::readable(path) {
        return Vec::new();
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return Vec::new();
    };
    if len == 0 {
        return Vec::new();
    }
    let span = (max_rows as u64)
        .saturating_mul(256)
        .max(8 * 1024)
        .min(len);
    let start = len.saturating_sub(span);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let body = if start > 0 {
        match text.find('\n') {
            Some(pos) => &text[pos + 1..],
            None => return Vec::new(),
        }
    } else {
        &text[..]
    };
    let mut rows: Vec<_> = body
        .lines()
        .filter_map(|line| crate::candle_csv::Row::parse(line).ok())
        .collect();
    if rows.len() > max_rows {
        rows.drain(..rows.len() - max_rows);
    }
    rows
}

/// BT #158: a canonical KRX row is requeue-eligible when its proof says
/// `krx_finality == Some(false)` for that exact row content and the row was
/// observed before this fire's venue settlement time. This uses the existing
/// settlement floor, never a calendar decision.
fn canonical_bucket_row_provisional(
    root: &str,
    task: &UpdateTask,
    bucket: &str,
    settlement_at: chrono::DateTime<Utc>,
) -> bool {
    if !matches!(task.period.as_str(), "D" | "W" | "M" | "Y") || task.catch_up.is_some() {
        return false;
    }
    let path = csv_path(root, &task.venue, &task.period, &task.code);
    let rows = read_row_tail(&path, 64);
    let Some(row) = rows.iter().rev().find(|row| {
        let date = chrono::DateTime::from_timestamp(normalize_daily_ts(row.candle.ts), 0)
            .map(|at| at.date_naive());
        date.is_some_and(|date| {
            update_bucket_id(&date.format("%Y-%m-%d").to_string(), &task.period) == bucket
        })
    }) else {
        return false;
    };
    if row.source != "kis" || !crate::candle_csv::is_hash(&row.proof_id) {
        return false;
    }
    let Ok(bytes) = std::fs::read(crate::candle_provenance::path(root, &row.proof_id)) else {
        return false;
    };
    if crate::candle_csv::sha(&bytes) != row.proof_id {
        return false;
    }
    let Ok(proof) = serde_json::from_slice::<crate::candle_provenance::Proof>(&bytes) else {
        return false;
    };
    if proof
        .krx_finality
        .as_ref()
        .and_then(|values| values.get(&row.content_hash()))
        .copied()
        != Some(false)
    {
        return false;
    }
    let Some(observed_at) = proof
        .provider_proofs
        .iter()
        .map(|page| {
            chrono::DateTime::parse_from_rfc3339(&page.response_at)
                .ok()
                .map(|at| at.with_timezone(&Utc))
        })
        .collect::<Option<Vec<_>>>()
        .and_then(|times| times.into_iter().min())
    else {
        return false;
    };
    observed_at < settlement_at
}

/// BT #158: after the D settlement boundary, a scheduled fire (or its breaker
/// auto-resume) that resumes or extends the same target campaign revisits only
/// previously settled coordinates whose canonical row was observed before the
/// fire's venue settlement time and is still provisional. The frozen manifest,
/// denominator and coordinate ids stay untouched. No calendar decision gates it.
fn requeue_provisional_settled_coords(
    root: &str,
    progress: &mut UpdateProgress,
    tasks: &[UpdateTask],
    now: chrono::DateTime<Utc>,
    scheduled_fire_date: Option<NaiveDate>,
    resuming: bool,
    same_day_merge: bool,
) -> Result<usize> {
    let Some(fire_date) = scheduled_fire_date else {
        return Ok(0);
    };
    if !(resuming || same_day_merge) {
        return Ok(0);
    }
    let mut requeued = 0usize;
    for task in tasks {
        if task.catch_up.is_some()
            || !matches!(task.period.as_str(), "D" | "W" | "M" | "Y")
        {
            continue;
        }
        let id = coordinate_id(progress, task);
        let eligible = progress.coordinates.get(&id).is_some_and(|state| {
            state.execution_state == UpdateExecutionState::Settled
                && state.coverage_state.is_complete()
        });
        if !eligible {
            continue;
        }
        let Some(date) = parse_target_date(task_target_date(progress, task)) else {
            continue;
        };
        if date != fire_date {
            continue;
        }
        let (hh, mm) = venue_settle_hhmm(&task.venue);
        let Some(settlement_at) = fire_date
            .and_hms_opt(hh, mm, 0)
            .map(|naive| naive.and_utc() - Duration::hours(9))
        else {
            continue;
        };
        if now < settlement_at {
            continue;
        }
        let bucket = task_bucket_id(progress, task);
        if !canonical_bucket_row_provisional(root, task, &bucket, settlement_at) {
            continue;
        }
        let state = progress
            .coordinates
            .get_mut(&id)
            .expect("eligible settled coordinate");
        state.execution_state = UpdateExecutionState::Queued;
        state.coverage_state = UpdateCoverageState::MissingRetryable;
        state.next_retry_at = None;
        state.last_error_class.clear();
        state.last_error.clear();
        state.proof_ids.clear();
        state.resolved_at = None;
        state.was_isolated = false;
        state.source.clear();
        state.kis_pages = None;
        state.commit_intent = None;
        state.kis_attempts = 0;
        state.ls_attempts = 0;
        requeued += 1;
    }
    if requeued > 0 {
        progress.requeued_provisional_count = progress
            .requeued_provisional_count
            .saturating_add(requeued);
        parallel_update::project(progress, tasks);
    }
    Ok(requeued)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateFailure {
    pub attempts: u32,
    pub last_error: String,
    pub last_failed_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateExecutionState {
    #[default]
    Queued,
    LsInflight,
    LsRetryWait,
    KisQueued,
    KisInflight,
    KisRetryWait,
    Settled,
}

impl UpdateExecutionState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::LsInflight => "ls_inflight",
            Self::LsRetryWait => "ls_retry_wait",
            Self::KisQueued => "kis_queued",
            Self::KisInflight => "kis_inflight",
            Self::KisRetryWait => "kis_retry_wait",
            Self::Settled => "settled",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCoverageState {
    CompleteLs,
    CompleteKis,
    SupplyUnavailable,
    NoTradeProved,
    NotExpected,
    #[default]
    MissingRetryable,
    FallbackUnsupported,
    Quarantined,
    RecoveryConflict,
    MissingTerminal,
    /// 레그 실행 직전 판정(PLAN-v0.3 §3.3): 수집 대상에서 빠졌거나 휴지통이다.
    /// 공급자를 부르지 않고 정산한다 — 분모에 남고(동결 계획·해시 불변) 결손으로
    /// 세지 않는다. 근거(`proof_ids`)는 판정 순간의 수집 대상 파일 해시다.
    TargetRemoved,
    ProviderGapUnhandled,
    ProviderGapExcluded,
}

impl UpdateCoverageState {
    fn as_str(self) -> &'static str {
        match self {
            Self::CompleteLs => "complete_ls",
            Self::CompleteKis => "complete_kis",
            Self::SupplyUnavailable => "supply_unavailable",
            Self::NoTradeProved => "no_trade_proved",
            Self::NotExpected => "not_expected",
            Self::MissingRetryable => "missing_retryable",
            Self::FallbackUnsupported => "fallback_unsupported",
            Self::Quarantined => "quarantined",
            Self::RecoveryConflict => "recovery_conflict",
            Self::MissingTerminal => "missing_terminal",
            Self::TargetRemoved => "target_removed",
            Self::ProviderGapUnhandled => "provider_gap_unhandled",
            Self::ProviderGapExcluded => "provider_gap_excluded",
        }
    }

    /// 더 받을 것이 없는 정산(재시도 없음). `TargetRemoved` 는 데이터가 있다는 뜻이
    /// 아니라 「수집 대상이 아니라 받지 않는다」는 뜻이다 — 상태 이름으로 구분해 센다.
    pub(crate) fn is_complete(self) -> bool {
        matches!(
            self,
            Self::CompleteLs
                | Self::CompleteKis
                | Self::NoTradeProved
                | Self::NotExpected
                | Self::TargetRemoved
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateCoordinateState {
    /// N7-§9-R durable command bound before the native attempt intent. It is
    /// diagnostic/recovery linkage. N14-D may separately grant one persisted LS
    /// send for an isolated Y coordinate in the next weekend window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) minute_policy_execution: Option<UpdateExecutionState>,
    pub commit_intent: Option<String>,
    pub manual_retry_id: Option<String>,
    /// Most recently finished command. It is audit history, never an active lock.
    pub last_manual_retry_id: Option<String>,
    pub manual_retry_ls_budget: u8,
    /// Physical sends reserved by the active durable command. `None` means the
    /// coordinate is not owned by an N7-R command; zero is exhausted and never
    /// refilled by restart or idempotent POST replay.
    pub manual_retry_ls_remaining: Option<u8>,
    pub manual_retry_kis_remaining: Option<u8>,
    pub manual_retry_total_remaining: Option<u8>,
    pub campaign_id: String,
    pub asset: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub bucket_id: String,
    pub execution_state: UpdateExecutionState,
    pub coverage_state: UpdateCoverageState,
    pub provider_bad_rows:Vec<String>,
    pub provider_gap_unhandled_count:usize,
    pub provider_gap_excluded_count:usize,
    pub ls_attempts: u32,
    pub kis_attempts: u32,
    pub kis_pages: Option<kis_pages::Journal>,
    pub kis_physical_calls: u32,
    pub halt: halt::Check,
    pub source: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub next_retry_at: Option<String>,
    pub last_error_class: String,
    pub last_error: String,
    pub proof_ids: Vec<String>,
    pub resolved_at: Option<String>,
    pub was_isolated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis_change: Option<crate::basis_change::BasisChange>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateScopeBlock {
    pub scope: String,
    pub reason: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub proof_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateAlert {
    pub key: String,
    pub severity: String,
    pub coordinate: String,
    pub bucket_id: String,
    pub error_class: String,
    pub first_seen: String,
    pub last_seen: String,
    pub count: u64,
    pub next_retry_at: Option<String>,
    pub proof_ids: Vec<String>,
}

fn store_dir(data_root: &str) -> PathBuf {
    Path::new(data_root).join("candle-store")
}

pub(crate) fn csv_path(data_root: &str, venue: &str, period: &str, code: &str) -> PathBuf {
    store_dir(data_root)
        .join(normalize_venue(venue))
        .join(period)
        .join(format!("{code}.csv"))
}

fn progress_path(data_root: &str) -> PathBuf {
    <CandleProgressStore as crate::backfill_util::ProgressStore>::progress_path(data_root)
}

fn update_progress_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_update.json")
}

fn completed_key(venue: &str, code: &str, period: &str) -> String {
    format!("{}:{}:{}", normalize_venue(venue), code, period)
}

/// One-time migration of the legacy venue-less layout (`candle-store/{period}/`)
/// into `candle-store/krx/{period}/`, and prefixing old progress keys with "krx:".
/// Idempotent: a no-op once the krx subtree exists.
pub fn migrate_legacy_layout(data_root: &str) {
    // Moving a CSV directory does not publish a physical-v2 projection. This
    // one-time old-layout operation therefore remains legacy-only and becomes
    // a no-op after ACTIVE selects the new store.
    let _permit = match crate::series_ledger_store::legacy_write(data_root) {
        Ok(permit) => permit,
        Err(error) => {
            tracing::warn!("legacy layout migration blocked: {error}");
            return;
        }
    };

    let base = store_dir(data_root);
    let krx = base.join("krx");
    for period in PERIODS {
        let legacy = base.join(period);
        let target = krx.join(period);
        if legacy.is_dir() && !target.exists() {
            let _ = std::fs::create_dir_all(&krx);
            if std::fs::rename(&legacy, &target).is_err() {
                // cross-device or partial: best-effort copy is out of scope; leave legacy.
                continue;
            }
        }
    }
    // Migrate progress completed keys ("code:period" → "krx:code:period") once.
    let mut progress = load_progress(data_root);
    let mut changed = false;
    let migrated: HashSet<String> = progress
        .completed
        .iter()
        .map(|k| {
            if k.matches(':').count() == 1 {
                changed = true;
                format!("krx:{k}")
            } else {
                k.clone()
            }
        })
        .collect();
    if changed {
        progress.completed = migrated;
        save_progress(data_root, &progress);
    }
}

/// 2026-07-30 ts 정규화 과도기의 updater 빌드가 일봉을 KST 자정 epoch(그 날짜
/// UTC 자정보다 9시간 이른 값)로 적재해, 정상(UTC 자정) 행과 **같은 날짜가 두
/// ts 로 공존**하는 파일이 남았다 — 실측 2026-08-02: nxt/D 68파일 1,454행
/// (07-30 20:30 NXT 갱신이 심볼 순서 앞 68개를 돌다 재배포로 끊긴 흔적, 그래서
/// 000660 은 오염·005930 은 무결). 그 파일들이 NX 응답의 일자 중복과 UN 병합의
/// 유령 행(다음날 봉이 전날 날짜로 끼는 현상)의 원본 원인이다.
///
/// D/W/M/Y ts 는 규약상 그 날짜의 UTC 자정(86400의 배수)이므로, 나머지가 있는
/// 행이 하나라도 보이는 파일만 `read_candles`(정규화+일자 dedup)로 되읽어 다시
/// 쓴다. 멱등이고 정상 파일은 건드리지 않는다. 과거 이관 회귀 전용이다.
/// 운영 read/merge는 이미 같은 정규화를 수행하므로
/// 매 부팅 전수 읽기는 제거했다(P0: listener 이전 대량 I/O 재발 방지).
#[cfg(test)]
pub fn heal_daily_ts_stamps(data_root: &str) {
    let base = store_dir(data_root);
    let Ok(venues) = std::fs::read_dir(&base) else {
        return;
    };
    let mut healed_files = 0usize;
    let mut healed_rows = 0usize;
    for venue in venues.flatten() {
        let venue_name = venue.file_name().to_string_lossy().to_string();
        // 스토어에는 정규화된 venue 디렉터리(krx/nxt)만 쓴다 — 그 외(_progress
        // 등 파일이나 낯선 디렉터리)는 read_candles 의 venue 정규화가 krx 로
        // 접히므로 아예 건너뛴다.
        if !venue.path().is_dir() || normalize_venue(&venue_name) != venue_name {
            continue;
        }
        for period in PERIODS {
            let Ok(entries) = std::fs::read_dir(venue.path().join(period)) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("csv") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let misaligned = text
                    .lines()
                    .filter(|l| {
                        l.split(',')
                            .next()
                            .and_then(|t| t.parse::<i64>().ok())
                            .is_some_and(|ts| ts.rem_euclid(86400) != 0)
                    })
                    .count();
                if misaligned == 0 {
                    continue;
                }
                let Some(code) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let healed = read_candles(data_root, &venue_name, period, code);
                if write_candles(data_root, &venue_name, period, code, &healed).is_ok() {
                    healed_files += 1;
                    healed_rows += misaligned;
                }
            }
        }
    }
    if healed_files > 0 {
        tracing::info!(
            "candle store: 과도기 KST-자정 일봉 스탬프 {healed_rows}행/{healed_files}파일을 UTC 자정 규약으로 정규화"
        );
    }
}

/// D/W/M/Y 봉 ts 를 규약(그 날짜의 **UTC 자정** — candle.rs
/// timeframe_convention_tests)으로 스냅한다. 정상 값(UTC 자정)에는 항등이고,
/// 2026-07-30 ts 정규화 과도기의 KST 자정 epoch(= 전날 15:00 UTC)는 KST 달력
/// 날짜가 같으므로 그 날짜의 UTC 자정으로 복원된다. 어떤 소스가 다시 KST
/// 스탬프를 흘려도 읽기/병합에서 여기로 걷혀 일자당 1행이 보장된다(재발 방지).
/// 분봉 ts 는 절대 시각 규약이므로 절대 이 함수를 태우면 안 된다.
pub fn normalize_daily_ts(ts: i64) -> i64 {
    (ts + crate::util::KST_OFFSET_SECS).div_euclid(86400) * 86400
}

/// Read stored candles for (venue, period, code), ascending by ts. Empty when absent.
/// 일봉 계열(D/W/M/Y)은 ts 를 `normalize_daily_ts` 로 스냅해 **일자당 1행**으로
/// dedup 해 돌려준다 — 과도기 KST-자정 스탬프가 남은 파일(실측 2026-08-02:
/// nxt/D 68개, 1,454행)도 모든 소비자(차트/백테스터/워치봇)가 즉시 깨끗한
/// 시계열을 본다. 같은 날짜가 두 ts 로 공존하면 정상(UTC 자정) 행의 원 ts 가
/// 더 커서 나중에 삽입되므로 정상 행이 이긴다.
pub fn read_candles(data_root: &str, venue: &str, period: &str, code: &str) -> Vec<Candle> {
    let path = csv_path(data_root, venue, period, code);
    if !crate::candle_wal::readable(&path) {
        return vec![];
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    #[cfg(test)]
    U11_READ_COST.with(|c| {
        let (bytes, rows) = c.get();
        c.set((bytes + text.len(), rows));
    });
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(c) = parse_candle_line(line) {
            out.push(c);
        }
    }
    out.sort_by_key(|c| c.ts);
    collapse_daily_rows(out, period)
}

/// 저장 규약 6/10컬럼 CSV 한 행 → `Candle`. 컬럼 수/파싱이 어긋나면 그 행을 버린다.
/// `read_candles` 와 `read_candles_tail` 이 **같은 파서**를 쓰게 하는 단일 지점이다.
fn parse_candle_line(line: &str) -> Option<Candle> {
    crate::candle_csv::parse_candle(line)
}

/// 일봉 계열이면 ts 를 규약(UTC 자정)으로 스냅한다. D는 일자당,
/// W/M/Y는 각각 ISO 주·월·년 버킷당 가장 느진 라벨 1행을 남긴다.
/// 분봉은 절대 시각 규약이라 그대로 둔다.
pub(crate) fn collapse_daily_rows(rows: Vec<Candle>, period: &str) -> Vec<Candle> {
    if minute_ncnt(period).is_some() {
        return rows;
    }
    let period = period.to_ascii_uppercase();
    let mut by_bucket: BTreeMap<i64, Candle> = BTreeMap::new();
    for mut c in rows {
        c.ts = normalize_daily_ts(c.ts);
        let bucket = match period.as_str() {
            "W" => chrono::DateTime::<Utc>::from_timestamp(c.ts, 0)
                .map(|dt| dt.date_naive().iso_week())
                .map(|iso| i64::from(iso.year()) * 100 + i64::from(iso.week()))
                .unwrap_or(c.ts),
            "M" => chrono::DateTime::<Utc>::from_timestamp(c.ts, 0)
                .map(|dt| {
                    let day = dt.date_naive();
                    i64::from(day.year()) * 100 + i64::from(day.month())
                })
                .unwrap_or(c.ts),
            "Y" => chrono::DateTime::<Utc>::from_timestamp(c.ts, 0)
                .map(|dt| i64::from(dt.date_naive().year()))
                .unwrap_or(c.ts),
            _ => c.ts,
        };
        // rows 는 ts 오름차순으로 들어오므로 같은 버킷의 마지막(가장
        // 느진) 소스 라벨이 승리한다. 복구 스크립트와 같은 판정이다.
        by_bucket.insert(bucket, c);
    }
    by_bucket.into_values().collect()
}

/// 스토어 파일 **끝에서 최근 `max_rows` 행만** 읽어 파싱한다.
///
/// # 왜 필요한가 — limit 과 무관한 전체 파싱 고정비
/// `read_candles` 는 `read_to_string` 으로 파일 전체를 읽고 전 행을 파싱·정렬한다.
/// 실측(000660, include_today=0, best-of-3): `period=3m` 에서 `limit=1` 이어도
/// krx 0.036s / nxt 0.071s / unified 0.111s 를 낸다 — 1분봉 파일이 krx 4.7MB(102,810행),
/// nxt 8.2MB(182,302행)라 그 전량 파싱이 고정비로 붙기 때문이다. 차트가 실제로 쓰는
/// 창은 최근 수천 봉뿐인데 매 요청 전량을 다시 파싱했다.
///
/// # 반환 규약
/// - `Some(rows)`: 꼬리 읽기로 답했다(파일 없음 = `Some(vec![])`).
/// - `None`: 이 경로로 **답할 수 없다** — 꼬리 구간이 ts 오름차순이 아니거나 I/O 가
///   실패한 경우다. 호출부는 `read_candles` 전체 읽기로 폴백해야 한다. 정렬 검사를
///   두는 이유: 꼬리 읽기는 "파일이 ts 오름차순"이라는 전제 위에서만 마지막 N행 =
///   최신 N봉이다. 쓰기 경로(`write_candles`)가 BTreeMap 순으로만 쓰므로 정상 파일은
///   항상 오름차순이지만, 외부에서 손댄 파일에 조용히 잘린 시계열을 내주면 안 된다.
pub fn read_candles_tail(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    max_rows: usize,
) -> Option<Vec<Candle>> {
    if crate::candle_trash::is_trashed(data_root, crate::collection_targets::Market::Kr, code).unwrap_or(true) { return Some(vec![]); }
    use std::io::{Read, Seek, SeekFrom};

    if max_rows == 0 {
        return Some(vec![]);
    }
    let path = csv_path(data_root, venue, period, code);
    if !crate::candle_wal::readable(&path) {
        return Some(vec![]);
    }
    let Ok(mut file) = std::fs::File::open(&path) else {
        return Some(vec![]); // 파일 없음 = 빈 시계열(전체 읽기와 같은 답)
    };
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return Some(vec![]);
    }
    // 필요한 바이트 구간을 **한 번에** 되읽는다. 청크를 조금씩 앞으로 붙여 가면
    // 이어붙이기와 개행 세기가 둘 다 누적 버퍼 전체를 다시 훑어 O(n²) 가 되고,
    // limit 이 큰 요청(생산 기본값 3분봉 limit=20000 → 1분봉 60,003행)에서는
    // 전체 읽기보다 **느려진다**(실측 0.90초 vs 0.14초). 한 행 크기를 넉넉히
    // 잡아 한 번에 읽고, 모자라면 구간을 2배로 넓혀 다시 읽는다 — 최악에도
    // 읽는 총 바이트가 최종 구간의 2배를 넘지 않는다.
    const EST_ROW_BYTES: u64 = 224; // v2 provenance/hash 포함; 부족하면 span을 확장한다
    let mut span = ((max_rows as u64).saturating_add(1))
        .saturating_mul(EST_ROW_BYTES)
        .max(8 * 1024)
        .min(len);
    let mut buf: Vec<u8>;
    let mut start;
    loop {
        start = len - span;
        buf = vec![0u8; span as usize];
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(&mut buf).ok()?;
        #[cfg(test)]
        U11_READ_COST.with(|c| {
            let (bytes, rows) = c.get();
            c.set((bytes + buf.len(), rows));
        });
        // max_rows 개의 **완전한** 행을 얻으려면 그 앞 개행까지 필요하다.
        if start == 0 || buf.iter().filter(|b| **b == b'\n').count() > max_rows {
            break;
        }
        span = span.saturating_mul(2).min(len);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0); // 청크 경계에서 잘렸을 수 있는 첫 행은 버린다
    }
    if lines.len() > max_rows {
        lines.drain(0..lines.len() - max_rows);
    }
    let mut out: Vec<Candle> = Vec::with_capacity(lines.len());
    for line in lines {
        #[cfg(test)]
        U11_READ_COST.with(|c| {
            let (bytes, rows) = c.get();
            c.set((bytes, rows + 1));
        });
        if let Some(c) = parse_candle_line(line) {
            if out.last().is_some_and(|prev| prev.ts > c.ts) {
                return None; // 오름차순 전제가 깨졌다 → 전체 읽기로
            }
            out.push(c);
        }
    }
    Some(collapse_daily_rows(out, period))
}

#[cfg(test)]
fn write_candles(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    candles: &[Candle],
) -> Result<()> {
    let permit = crate::series_ledger_store::runtime_write(data_root)?;
    write_candles_with_permit(&permit, data_root, venue, period, code, candles)
}

#[cfg(test)]
fn write_candles_with_permit(
    permit: &crate::series_ledger_store::RuntimeWritePermit,
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    candles: &[Candle],
) -> Result<()> {
    let path = csv_path(data_root, venue, period, code);
    permit.check_coordinate(
        Path::new(data_root),
        &crate::candle_wal::coordinate(data_root, &path)?,
    )?;
    crate::candle_integrity::validate_or_quarantine(
        data_root,
        &format!("equity/{venue}/{period}/{code}"),
        "candle_store",
        candles,
    )?;
    let coordinate = crate::candle_wal::coordinate(data_root, &path)?;
    let old = crate::candle_csv::read(&path)?;
    let mut rows = crate::candle_provenance::attribute(data_root, &coordinate, candles, period)?;
    for row in &mut rows {
        if row.source == "legacy_unattributed" {
            if let Some(previous) = old.iter().find(|prev| prev.candle == row.candle) {
                *row = previous.clone();
            }
        }
    }
    crate::candle_wal::merge_runtime(
        permit,
        data_root,
        &path,
        rows,
        period,
        crate::candle_wal::MergeMode::Replace,
    )?;
    Ok(())
}

/// Merge `new` into the existing store for (venue, period, code), de-duped by ts.
/// Holds the per-file lock across the whole read→merge→write-then-rename critical
/// section, so a concurrent writer on the SAME file (backfill vs daily updater)
/// can never lose rows to a read-merge-write race: whoever writes second re-reads
/// the first writer's rows under the lock before writing. This is the ONLY
/// production write path for store files.
#[cfg(test)]
pub async fn merge_write(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    new: &[Candle],
) -> Result<usize> {
    merge_write_from_source(data_root, venue, period, code, new, "ls:t8451,t8452", false).await
}

pub(crate) async fn merge_write_kis(
    root: &str,
    venue: &str,
    period: &str,
    code: &str,
    rows: &[Candle],
) -> Result<usize> {
    merge_write_from_source(root, venue, period, code, rows, "kis:primary", true).await
}

#[cfg(test)]
static TEST_OFFLOADED_MERGE_CALLS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(Default::default);
#[cfg(test)]
fn test_merge_root_key(root: &str) -> String {
    std::fs::canonicalize(root)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| root.to_owned())
}
#[cfg(test)]
pub(crate) fn test_offloaded_merge_runtime_reset(root: &str) {
    TEST_OFFLOADED_MERGE_CALLS
        .lock()
        .unwrap()
        .remove(&test_merge_root_key(root));
}
#[cfg(test)]
pub(crate) fn test_offloaded_merge_runtime_count(root: &str) -> usize {
    TEST_OFFLOADED_MERGE_CALLS
        .lock()
        .unwrap()
        .get(&test_merge_root_key(root))
        .copied()
        .unwrap_or(0)
}
#[cfg(test)]
fn record_offloaded_merge_call(root: &str) {
    *TEST_OFFLOADED_MERGE_CALLS
        .lock()
        .unwrap()
        .entry(test_merge_root_key(root))
        .or_default() += 1;
}
#[cfg(not(test))]
fn record_offloaded_merge_call(_root: &str) {}
#[cfg(test)]
#[derive(Default)]
struct MergeBlockingHookState {
    entered: bool,
    active: bool,
    finished: bool,
    peers_done: usize,
    peers_done_at_release: usize,
}
#[cfg(test)]
struct MergeBlockingHook {
    code: String,
    state: Mutex<MergeBlockingHookState>,
}
#[cfg(test)]
impl MergeBlockingHook {
    /// Test injection: stay on the blocking thread for at least 200 ms and
    /// until the peer workers report completion (bounded so a blocked runtime
    /// thread fails the assertion instead of hanging).
    fn block(&self) {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        {
            let mut state = self.state.lock().unwrap();
            state.entered = true;
            state.active = true;
        }
        loop {
            {
                let mut state = self.state.lock().unwrap();
                if state.peers_done >= 3 && started.elapsed() >= Duration::from_millis(200) {
                    state.active = false;
                    state.finished = true;
                    state.peers_done_at_release = state.peers_done;
                    break;
                }
                if started.elapsed() >= Duration::from_secs(5) {
                    state.active = false;
                    state.finished = true;
                    state.peers_done_at_release = state.peers_done;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
#[cfg(test)]
static TEST_MERGE_BLOCKING_HOOKS: LazyLock<Mutex<HashMap<String, Arc<MergeBlockingHook>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
struct MergeBlockingHookGuard(String);
#[cfg(test)]
impl Drop for MergeBlockingHookGuard {
    fn drop(&mut self) {
        if let Ok(mut hooks) = TEST_MERGE_BLOCKING_HOOKS.lock() {
            hooks.remove(&self.0);
        }
    }
}
#[cfg(test)]
fn install_merge_blocking_hook(
    root: &str,
    code: &str,
) -> (Arc<MergeBlockingHook>, MergeBlockingHookGuard) {
    let key = std::fs::canonicalize(root)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| root.to_owned());
    let hook = Arc::new(MergeBlockingHook {
        code: code.to_owned(),
        state: Mutex::new(MergeBlockingHookState::default()),
    });
    TEST_MERGE_BLOCKING_HOOKS
        .lock()
        .unwrap()
        .insert(key.clone(), hook.clone());
    (hook, MergeBlockingHookGuard(key))
}

/// Source-aware merge used by the approved KIS fallback. N7-D preserves the
/// original row proof and rejects unproved bases before filling absent timestamps.
async fn merge_write_from_source(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    new: &[Candle],
    source: &str,
    missing_only: bool,
) -> Result<usize> {
    let _maintenance_writer = collection_gate::writer(data_root)?;
    let normalized_root = std::fs::canonicalize(data_root)?;
    let data_root = normalized_root.to_str().context("non-UTF8 root")?;
    // Keep this admission visible to the M2 boundary scanner, then retry only
    // typed contention before any quarantine, CSV lock, or WAL mutation.
    let first = (|| -> crate::series_ledger_store::Result<_> {
        let permit = crate::series_ledger_store::runtime_write(data_root)?;
        Ok(permit)
    })();
    let permit = match first {
        Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
            runtime_write_after_contention(data_root).await?
        }
        result => result?,
    };
    let path = csv_path(data_root, venue, period, code);
    let mode = if source == "kis:primary" {
        crate::candle_wal::MergeMode::KisAfterLegacy
    } else if missing_only {
        crate::candle_wal::MergeMode::MissingOnly
    } else {
        crate::candle_wal::MergeMode::Upsert
    };
    // Task-local provenance/collection context and the M2 exclusion/integrity
    // gates must be sampled/accepted before the blocking merge worker runs.
    let prov_active = crate::candle_provenance::active();
    let prov_proofs = crate::candle_provenance::captured();
    let wal_intent = current_collection_intent();
    let hook_root = data_root.to_owned();
    let hook_code = code.to_owned();
    let admission_root = data_root.to_owned();
    let admission_code = code.to_owned();
    let admission_venue = venue.to_owned();
    let admission_period = period.to_owned();
    let admission_source = source.to_owned();
    let admission_new = new.to_vec();
    let (permit, excluded) = tokio::task::spawn_blocking(
        move || -> Result<(
            crate::series_ledger_store::RuntimeWritePermit,
            Option<usize>,
        )> {
            // 모든 프로덕션 candle 쓰기가 이 함수를 지나므로, 스케줄러 목록 필터뿐 아니라
            // 온디맨드/재개 경로도 여기서 다시 잠근다. 격리 뒤 한 경로가 행을 되살리는 사고를
            // 막는 최종 방어선이다.
            if is_ingestion_excluded(&admission_code) {
                return Ok((
                    permit,
                    Some(
                        read_candles(
                            &admission_root,
                            &admission_venue,
                            &admission_period,
                            &admission_code,
                        )
                        .len(),
                    ),
                ));
            }
            crate::candle_integrity::validate_or_quarantine(
                &admission_root,
                &format!("equity/{admission_venue}/{admission_period}/{admission_code}"),
                &admission_source,
                &admission_new,
            )?;
            Ok((permit, None))
        },
    )
    .await
    .map_err(|error| anyhow!("merge_write_admission_blocking_failed: {error}"))??;
    if let Some(count) = excluded {
        return Ok(count);
    }
    let lock = crate::backfill_util::file_lock(&path);
    let mut attributed_rows: Option<Vec<crate::candle_csv::Row>> = None;
    let mut permit = Some(permit);
    let mut retry_idx = 0usize;
    loop {
        let guard = lock.lock().await;
        let in_permit = permit.take().expect("merge permit");
        let blocking_root = data_root.to_owned();
        let blocking_path = path.clone();
        let blocking_new = new.to_vec();
        let blocking_period = period.to_owned();
        let rows = attributed_rows.clone();
        let proofs = if prov_active {
            prov_proofs.clone()
        } else {
            Vec::new()
        };
        let intent = wal_intent.clone();
        let hook_root = hook_root.clone();
        let hook_code = hook_code.clone();
        let (returned_permit, returned_rows, result) = tokio::task::spawn_blocking(move || {
            #[cfg(test)]
            {
                if let Some(hook) = TEST_MERGE_BLOCKING_HOOKS
                    .lock()
                    .ok()
                    .and_then(|hooks| hooks.get(&hook_root).cloned())
                {
                    if hook.code == hook_code {
                        hook.block();
                    }
                }
            }
            #[cfg(not(test))]
            {
                let _ = (&hook_root, &hook_code);
            }
            run_scoped_blocking_merge(
                in_permit,
                blocking_root,
                blocking_path,
                rows,
                blocking_new,
                blocking_period,
                mode,
                prov_active,
                proofs,
                intent,
            )
        })
        .await
        .map_err(|error| anyhow!("merge_write_blocking_failed: {error}"))?;
        permit = Some(returned_permit);
        if returned_rows.is_some() {
            attributed_rows = returned_rows;
        }
        match result {
            Ok(count) => return Ok(count),
            Err(error)
                if crate::candle_wal::is_pre_commit_generation_busy(&error)
                    && retry_idx < crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS.len() =>
            {
                let delay_ms = crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS[retry_idx];
                retry_idx += 1;
                drop(guard);
                drop(permit.take());
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                permit = Some(runtime_write_after_contention(data_root).await?);
            }
            Err(error) => return Err(error),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_scoped_blocking_merge(
    permit: crate::series_ledger_store::RuntimeWritePermit,
    data_root: String,
    path: PathBuf,
    rows: Option<Vec<crate::candle_csv::Row>>,
    new: Vec<Candle>,
    period: String,
    mode: crate::candle_wal::MergeMode,
    prov_active: bool,
    prov_proofs: Vec<crate::candle_ingestion::ProviderProof>,
    wal_intent: Option<String>,
) -> (
    crate::series_ledger_store::RuntimeWritePermit,
    Option<Vec<crate::candle_csv::Row>>,
    Result<usize>,
) {
    let inner = async move {
        let rows = match rows {
            Some(rows) => rows,
            None => match common_engine::attribute_normalized_rows(&data_root, &path, &new, &period) {
                Ok(rows) => rows,
                Err(error) => return (permit, None, Err(error)),
            },
        };
        record_offloaded_merge_call(&data_root);
        let result = crate::candle_wal::merge_runtime(
            &permit,
            &data_root,
            &path,
            rows.clone(),
            &period,
            mode,
        );
        (permit, Some(rows), result)
    };
    let mut future: Pin<
        Box<
            dyn Future<
                    Output = (
                        crate::series_ledger_store::RuntimeWritePermit,
                        Option<Vec<crate::candle_csv::Row>>,
                        Result<usize>,
                    ),
                >,
        >,
    > = Box::pin(inner);
    if let Some(intent) = wal_intent {
        future = Box::pin(crate::candle_wal::collection_scope(intent, future));
    }
    if prov_active {
        future = Box::pin(crate::candle_provenance::scope(async move {
            for proof in prov_proofs {
                crate::candle_provenance::capture(proof);
            }
            future.await
        }));
    }
    futures::executor::block_on(future)
}

#[allow(clippy::too_many_arguments)]
async fn domestic_period_admission(
    state: &EngineState,
    venue: &str,
    code: &str,
    period: &str,
    bucket_id: &str,
    exact_target: &str,
    start: &str,
    end: &str,
    source_cursor: &str,
    capability_override: Option<crate::weekend_period_queue::WeekendTransportCapability>,
) -> Result<Option<crate::weekend_period_queue::PeriodAdmission>> {
    if !matches!(period, "W" | "M" | "Y") || matches!(normalize_venue(venue), "krx" | "nxt") {
        return Ok(None);
    }
    let capability = match (capability_override, state.ls_auth.as_ref()) {
        (Some(capability), _) => capability,
        (None, Some(ls)) => ls.weekend_transport_capability().await,
        (None, None) => crate::weekend_period_queue::WeekendTransportCapability::default(),
    };
    let physical_ts = NaiveDate::parse_from_str(exact_target, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(exact_target, "%Y%m%d"))
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|instant| instant.and_utc().timestamp());
    crate::weekend_period_queue::admit_confirmed_period(
        &state.data_root,
        "kr",
        normalize_venue(venue),
        code,
        period,
        bucket_id,
        exact_target,
        physical_ts,
        &format!("Asia/Seoul:{start}:{end}"),
        &format!("equity_kr:{}", normalize_venue(venue)),
        source_cursor,
        end,
        capability,
    )
}

fn kr_minute_leg_admitted(root: &str, venue: &str, code: &str, period: &str) -> bool {
    minute_ncnt(period).is_none() || (matches!(normalize_venue(venue), "krx" | "nxt")
        && crate::collection_targets::evaluate_minute_leg(
            root, crate::collection_targets::Market::Kr, code, period,
        ) == crate::collection_targets::MinuteLegDecision::Admitted)
}

#[derive(Debug, thiserror::Error)]
#[error("minute_collection_not_admitted")]
struct MinuteCollectionUnavailable;

/// BT #160: carries the backfill leg's basis_mismatch marker to the backfill
/// loop so it is persisted in BackfillProgress.basis_markers instead of being
/// lost when the per-leg checkpoint file is removed. Display keeps the original
/// error text so existing logs/tests see the same reason.
#[derive(Debug)]
struct BackfillBasisHold {
    message: String,
    key: String,
    state: UpdateCoordinateState,
}
impl std::fmt::Display for BackfillBasisHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for BackfillBasisHold {}

fn backfill_basis_hold(
    progress: &UpdateProgress,
    task: &UpdateTask,
    error: &anyhow::Error,
) -> Option<BackfillBasisHold> {
    if !matches!(task.period.as_str(), "D" | "W" | "M" | "Y") {
        return None;
    }
    let id = coordinate_id(progress, task);
    let state = progress.coordinates.get(&id).or_else(|| {
        progress.coordinates.values().find(|state| {
            state.venue.eq_ignore_ascii_case(&task.venue)
                && state.symbol == task.code
                && state.timeframe == task.period
        })
    })?;
    if state.last_error_class != "basis_mismatch" && state.basis_change.is_none() {
        return None;
    }
    let mut marker = state.clone();
    marker.kis_pages = None;
    if marker.market.is_empty() {
        marker.market = "kr".into();
    }
    if marker.venue.is_empty() {
        marker.venue = normalize_venue(&task.venue).into();
    }
    if marker.symbol.is_empty() {
        marker.symbol = task.code.clone();
    }
    if marker.timeframe.is_empty() {
        marker.timeframe = task.period.clone();
    }
    // Backfill legs stage their coordinate without a bucket; record the real
    // bucket so U10 settle can prove the candidate covers this hold.
    marker.bucket_id = task_bucket_id(progress, task);
    marker.resolved_at = None;
    marker.was_isolated = true;
    Some(BackfillBasisHold {
        message: format!("{error:#}"),
        key: completed_key(&task.venue, &task.code, &task.period),
        state: marker,
    })
}

/// Backfill one (venue, symbol, period): walk the chart cursor backward to
/// FLOOR_DATE, merging into the on-disk store. Returns the total stored bar count.
async fn backfill_symbol_period(
    state: &EngineState,
    venue: &str,
    code: &str,
    period: &str,
) -> Result<usize> {
    let _maintenance_writer = collection_gate::writer(&state.data_root)?;
    let lock = collection_gate::coordinate_lock(&state.data_root, venue, period, code);
    let _coordinate = lock.lock().await;
    let _slot = collection_gate::enter(
        state,
        period,
        Some(collection_gate::deadline_or(
            std::time::Instant::now() + FETCH_TIMEOUT_DEEP,
        )),
    )
    .await
    .ok_or_else(|| anyhow!("collection_capacity_wait: collection window exceeded"))?;
    if !kr_minute_leg_admitted(&state.data_root, venue, code, period)
        || collection_gate::automatic_collection_paused(&state.data_root)
    {
        return Err(MinuteCollectionUnavailable.into());
    }
    let now = Utc::now();
    let target = crate::util::today_kst_date().to_string();
    let task = UpdateTask {
        venue: venue.into(),
        code: code.into(),
        period: period.into(),
        key: completed_key(venue, code, period),
        catch_up: None,
    };
    let mut progress = UpdateProgress {
        target_date: target.clone(),
        ..Default::default()
    };
    let floor = backfill_floor_date(&state.data_root);
    let coordinate = UpdateCoordinateState {
        kis_pages: Some(kis_pages::Journal::new(
            period,
            &floor,
            &target.replace('-', ""),
        )?),
        ..Default::default()
    };
    progress
        .coordinates
        .insert(coordinate_id(&progress, &task), coordinate);
    let outcome = if period == "1m" {
        let hash = crate::util::sha256_hex(task.key.as_bytes());
        let checkpoint = store_dir(&state.data_root).join("minute-backfill").join(format!("{hash}.json"));
        match std::fs::read(&checkpoint) {
            Ok(bytes) => progress = serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let target = progress.target_date.clone();
        // A walk that stopped only at its per-run page cap resumes at the saved
        // cursor with a fresh run budget (calls and deadline); anything else
        // keeps its fail-closed state.
        let id = coordinate_id(&progress, &task);
        if let Some(coordinate) = progress.coordinates.get_mut(&id) {
            if coordinate
                .kis_pages
                .as_mut()
                .is_some_and(|journal| journal.reset_run_budget_for_resume())
            {
                coordinate.kis_physical_calls = 0;
            }
        }
        let result = KIS_PAGE_CHECKPOINT.scope(
            checkpoint.clone(), kis_pages::collect(state, &task, &target, now, &mut progress, false),
        ).await;
        let result = match result {
            // The journal recorded `CapReached` before bailing. That ends this
            // run's page budget, not the walk: the checkpoint (cursor and page
            // proofs) stays so the next backfill resumes at the same depth with
            // a fresh run budget instead of restarting from the recent end.
            Err(error) if error.to_string().contains("cap_reached") => {
                tracing::warn!(
                    coordinate = %task.key,
                    reason = "cap_reached",
                    "KIS minute backfill paused at per-run cap; checkpoint cursor preserved for next run"
                );
                return Err(error);
            }
            other => other?,
        };
        if matches!(result, UpdateProviderSuccess::Complete { .. }) {
            std::fs::remove_file(checkpoint)?;
        }
        result
    } else {
        // D/W/M/Y page checkpoints must never reach the campaign-wide
        // `_update.json` via save_update_progress. A walk stopped at a per-run
        // cap preserves its cursor (like 1m) so the next run resumes; other
        // outcomes keep the previous fresh-start cleanup contract.
        let hash = crate::util::sha256_hex(task.key.as_bytes());
        let checkpoint = store_dir(&state.data_root).join("kis-backfill").join(format!("{hash}.json"));
        match std::fs::read(&checkpoint) {
            Ok(bytes) => progress = serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let target = if progress.target_date.is_empty() {
            target
        } else {
            progress.target_date.clone()
        };
        let id = coordinate_id(&progress, &task);
        if let Some(coordinate) = progress.coordinates.get_mut(&id) {
            if coordinate
                .kis_pages
                .as_mut()
                .is_some_and(|journal| journal.reset_run_budget_for_resume())
            {
                coordinate.kis_physical_calls = 0;
            }
        }
        let result = KIS_PAGE_CHECKPOINT.scope(
            checkpoint.clone(), kis_pages::collect(state, &task, &target, now, &mut progress, false),
        ).await;
        let outcome = match result {
            Err(error) if error.to_string().contains("cap_reached") => {
                tracing::warn!(
                    coordinate = %task.key,
                    error = %error,
                    "KIS backfill paused at per-run cap; checkpoint cursor preserved for next run"
                );
                return Err(error);
            }
            other => {
                match std::fs::remove_file(&checkpoint) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => tracing::warn!(%error, "KIS backfill checkpoint cleanup failed"),
                }
                other
            }
        };
        match outcome {
            Ok(success) => success,
            Err(error) => {
                if let Some(hold) = backfill_basis_hold(&progress, &task, &error) {
                    return Err(anyhow::Error::new(hold));
                }
                return Err(error);
            }
        }
    };
    match outcome {
        UpdateProviderSuccess::Complete { rows, .. } => Ok(rows),
        UpdateProviderSuccess::ProviderGap { rows, unhandled, excluded, .. } => anyhow::bail!(
            "KIS backfill ended with provider gap: rows={rows} unhandled={unhandled} excluded={excluded}"
        ),
        _ => anyhow::bail!("KIS backfill not complete"),
    }
}

struct LoadedSymbols {
    symbols: Vec<Symbol>,
    proof_id: String,
}

/// Checked loader used by the incremental updater. Missing, unreadable, malformed,
/// and empty masters all block the scope before the first provider call.
fn load_symbols_checked(data_root: &str) -> Result<LoadedSymbols> {
    let path = Path::new(data_root).join("shared/catalog/kr/symbols.json");
    let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    let symbols = serde_json::from_slice::<Vec<Symbol>>(&bytes)
        .with_context(|| format!("parse {}", path.display()))?;
    if symbols.is_empty() {
        return Err(anyhow!("domestic symbol master contains zero symbols"));
    }
    Ok(LoadedSymbols {
        symbols,
        proof_id: crate::util::sha256_hex(&bytes),
    })
}

/// 정기 갱신·백필의 작업 집합(C3, PLAN-v0.3 §3.3) = 수집 대상 실효 집합(전체 = 마스터,
/// 목록 = 목록 ∩ 마스터, 수집 제외·휴지통 제외). `proof_id` 는 실효 집합 해시라 목록을
/// 바꾸면 실제 수집 대상과 진행 기록의 해시도 함께 바뀐다.
/// 대상 파일·마스터를 못 읽으면 오류(모름 — 빈 작업 집합이 아니다).
fn load_target_symbols(data_root: &str) -> Result<LoadedSymbols> {
    let effective = crate::collection_targets::effective_set(
        data_root,
        crate::collection_targets::Market::Kr,
    )?;
    let mut loaded = load_symbols_checked(data_root)?;
    loaded.symbols.retain(|symbol| effective.contains(&symbol.code));
    loaded.proof_id = effective.proof_id;
    Ok(loaded)
}

/// 레그 실행 직전 판정의 국장 판(수집 대상에서 빠졌거나 휴지통이면 근거 해시).
fn kr_leg_removed(data_root: &str, code: &str) -> Option<String> {
    crate::collection_targets::leg_removed(
        data_root,
        crate::collection_targets::Market::Kr,
        code,
    )
}

/// Compatibility projection for read/backfill consumers. The incremental updater
/// uses [`load_symbols_checked`] and therefore never turns this fallback into a
/// successful zero-task campaign.
pub(crate) fn load_symbols(data_root: &str) -> Vec<Symbol> {
    load_symbols_checked(data_root)
        .map(|loaded| loaded.symbols)
        .unwrap_or_default()
}

/// Bars a full LS minute-history fetch is expected to hold: LS retains ~1 year and
/// a KRX regular session has ~385 one-minute bars (≈250 trading days × 385 / ncnt).
fn minute_full_year_bars(ncnt: u32) -> u64 {
    (250 * 385) / ncnt.max(1) as u64
}

/// How stale (calendar days vs "today" KST) a minute store's newest bar may be
/// and still count as complete. 4 days tolerates a weekend plus one holiday; a
/// store whose newest bar is older (e.g. the krx 1m stores frozen at 2026-07-10
/// by the starved daily updater) is treated as INCOMPLETE so the next backfill
/// re-queues and re-fetches it (self-heal).
const MINUTE_STORE_MAX_STALE_DAYS: i64 = 4;

/// Newest stored bar's calendar date, parsed from the file tail (rows are written
/// ascending, so the last full line holds the newest ts). None when the store is
/// missing/empty/unparseable. Bar ts encodes the KST wall-clock minute as a UTC
/// epoch, so a plain UTC date recovers the KST calendar date (and even a ±9h
/// ambiguity is irrelevant at a multi-day threshold). Reads only a 4KB tail, so
/// scanning every completed key per run stays cheap.
fn newest_stored_bar_date(path: &Path) -> Option<NaiveDate> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let take = len.min(4096);
    f.seek(SeekFrom::End(-(take as i64))).ok()?;
    let mut buf = Vec::with_capacity(take as usize);
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    // Last line first; earlier (possibly chunk-truncated) lines are only fallback.
    let ts = text
        .lines()
        .rev()
        .find_map(|l| l.split(',').next().and_then(|t| t.parse::<i64>().ok()))?;
    chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.date_naive())
}

/// A store that HAS bars but whose newest bar is more than
/// MINUTE_STORE_MAX_STALE_DAYS behind `today`. Such a key must be re-queued even
/// when `minute_settled` certified it: that certification means "the fetch
/// reached the genuine end of history AT FETCH TIME", and staleness means the
/// end of history has since moved on without us. Empty/missing stores are NOT
/// stale — the depth/settled logic owns those, so a settled genuine-empty probe
/// (NXT-unlisted symbol) does not get re-fetched every run.
fn minute_store_stale(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    today: NaiveDate,
) -> bool {
    match newest_stored_bar_date(&csv_path(data_root, venue, period, code)) {
        Some(newest) => (today - newest).num_days() > MINUTE_STORE_MAX_STALE_DAYS,
        None => false,
    }
}

/// Whether a "completed" minute store looks plausibly complete on disk — used to
/// re-queue completions poisoned by earlier runs that marked rate-limit-truncated
/// (or empty) fetches as done. Threshold: a quarter of the full ~1-year depth
/// (1m ≈ 24k bars — observed full stores hold 3만~9만봉, truncated ones ≤ ~5천).
/// Empty/missing files are never plausible. Genuinely young or NXT-unlisted
/// symbols fail the check and simply get re-fetched — cheap, since their real
/// history is short (a page or two) or a single empty probe.
/// Depth alone is NOT enough: a deep store whose newest bar is more than
/// MINUTE_STORE_MAX_STALE_DAYS behind `today` (the frozen-updater incident) also
/// fails, so the backfill re-fetches the missing tail.
fn minute_store_plausibly_complete(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    ncnt: u32,
    today: NaiveDate,
) -> bool {
    let need = (minute_full_year_bars(ncnt) / 4).max(1);
    let path = csv_path(data_root, venue, period, code);
    let Ok(meta) = std::fs::metadata(&path) else {
        return false;
    };
    if meta.len() == 0 {
        return false;
    }
    // v2 provenance changes row width; file size cannot prove row coverage.
    let deep = std::fs::read_to_string(&path)
        .map(|t| {
            t.lines()
                .filter(|line| parse_candle_line(line).is_some())
                .take(need as usize)
                .count() as u64
                >= need
        })
        .unwrap_or(false);
    deep && !minute_store_stale(data_root, venue, period, code, today)
}

fn load_progress(data_root: &str) -> BackfillProgress {
    <CandleProgressStore as crate::backfill_util::ProgressStore>::load_progress(data_root)
}

#[cfg(test)]
thread_local! {
    static TEST_BACKFILL_PROGRESS_SAVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
static TEST_BACKFILL_SAVES_BY_ROOT: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Default::default);

type BackfillReleaseKey = (String, String, String, String);
static BACKFILL_BASIS_RELEASED: LazyLock<Mutex<BTreeSet<BackfillReleaseKey>>> =
    LazyLock::new(Default::default);

fn backfill_release_key(root: &str, venue: &str, symbol: &str, period: &str) -> BackfillReleaseKey {
    (
        collection_gate::canonical_root_path(root)
            .to_string_lossy()
            .into_owned(),
        normalize_venue(venue).to_ascii_lowercase(),
        symbol.to_string(),
        period.to_string(),
    )
}

/// BT #160: apply admin reimport releases to a backfill marker map. `consume`
/// is true only when the running backfill's own in-memory progress is updated;
/// plain saves filter without consuming so a later flush cannot resurrect a
/// released hold.
fn apply_backfill_releases(
    root: &str,
    markers: &mut BTreeMap<String, UpdateCoordinateState>,
    consume: bool,
) {
    let root_key = collection_gate::canonical_root_path(root)
        .to_string_lossy()
        .into_owned();
    let mut released = BACKFILL_BASIS_RELEASED.lock().unwrap();
    markers.retain(|_, state| {
        let venue = normalize_venue(&state.venue).to_ascii_lowercase();
        !released.iter().any(|(r, v, s, p)| {
            r == &root_key && v == &venue && s == &state.symbol && p == &state.timeframe
        })
    });
    if consume {
        released.retain(|(r, _, _, _)| r != &root_key);
    }
}

fn clear_backfill_release_for(root: &str, venue: &str, symbol: &str, period: &str) {
    let key = backfill_release_key(root, venue, symbol, period);
    BACKFILL_BASIS_RELEASED.lock().unwrap().remove(&key);
}

fn save_progress(data_root: &str, progress: &BackfillProgress) {
    let mut saved = progress.clone();
    apply_backfill_releases(data_root, &mut saved.basis_markers, false);
    crate::backfill_util::save_progress_json(&progress_path(data_root), &saved);
    #[cfg(test)]
    {
        TEST_BACKFILL_PROGRESS_SAVES.with(|count| count.set(count.get() + 1));
        *TEST_BACKFILL_SAVES_BY_ROOT.lock().unwrap().entry(data_root.to_string()).or_default() += 1;
    }
    *PROGRESS.lock().unwrap() = Some((data_root.to_string(), saved));
}

/// BT #144: bounded retry schedule for transient startup contention.
/// Attempt 1 waits 5s, then 15s, 45s, ... up to six retries.
const BACKFILL_STARTUP_RETRY_BACKOFF_SECS: [u64; 6] = [5, 15, 45, 135, 405, 1215];

/// BT #141/#144: record an immediate startup failure in the checkpoint without
/// touching the resume contract fields (`completed`, `venues`, `periods`).
///
/// `auto_retry` is true only for checkpoint resumes driven by the resumer
/// (boot/#139, paused/#68/#141, and their retries). Manual API starts and the
/// 30-second reseed tick keep their externally supplied request scope: they
/// record `last_error` but never re-interpret the request as the older
/// checkpoint scope, and never fabricate `paused_resume_pending` on a finished
/// checkpoint or disturb an already armed resume slot.
impl crate::backfill_util::StartupFailureProgress for BackfillProgress {
    fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn set_last_error(&mut self, reason: &str) {
        self.last_error = Some(reason.to_string());
    }

    fn updated_at_mut(&mut self) -> &mut String {
        &mut self.updated_at
    }

    fn apply_startup_failure(&mut self, reason: &str, transient: bool, auto_retry: bool) -> bool {
        let before = (
            self.last_error.as_deref() == Some(reason),
            self.startup_retry_pending,
            self.startup_retry_attempts,
            self.startup_retry_next_at.clone(),
            self.paused_resume_pending,
        );
        self.last_error = Some(reason.to_string());
        if auto_retry {
            // BT #144 B1: a failure outside an armed retry starts a fresh window.
            // Otherwise a cap reached in an earlier window leaves attempts=6 and the
            // next boot / pause->resume gets zero retries.
            if !self.startup_retry_pending {
                self.startup_retry_attempts = 0;
            }
            if transient
                && self.startup_retry_attempts < BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32
            {
                self.startup_retry_pending = true;
                self.startup_retry_next_at = None;
                // Only a checkpoint resume reaches here, so reviving the consumed
                // marker is safe and preserves the #141 pause contract.
                self.paused_resume_pending = true;
            } else {
                self.startup_retry_pending = false;
                self.startup_retry_next_at = None;
                if !transient {
                    // A durable failure ends this retry window; the next fresh
                    // resume attempt gets the full budget again.
                    self.startup_retry_attempts = 0;
                }
            }
        } else if !self.startup_retry_pending {
            // A finished checkpoint's manual/reload failure must not leave a stale
            // retry count behind, but an armed resume slot stays untouched.
            self.startup_retry_attempts = 0;
        }
        let after = (
            self.last_error.as_deref() == Some(reason),
            self.startup_retry_pending,
            self.startup_retry_attempts,
            self.startup_retry_next_at.clone(),
            self.paused_resume_pending,
        );
        before != after
    }

}

impl crate::backfill_util::StartupFailureProgress for UpdateProgress {
    fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn set_last_error(&mut self, reason: &str) {
        self.last_error = Some(reason.to_string());
    }

    fn updated_at_mut(&mut self) -> &mut String {
        &mut self.updated_at
    }
}

struct CandleProgressStore;

impl crate::backfill_util::ProgressStore for CandleProgressStore {
    type Progress = BackfillProgress;

    fn store_dir(data_root: &str) -> PathBuf {
        store_dir(data_root)
    }

    fn progress_file() -> &'static str {
        "_progress.json"
    }
}


fn record_backfill_startup_error(
    data_root: &str,
    reason: &str,
    transient: bool,
    auto_retry: bool,
) -> bool {
    crate::backfill_util::record_startup_failure(
        data_root,
        reason,
        transient,
        auto_retry,
        |root| Some(load_progress(root)),
        save_progress,
    );
    // BT #163: do not wake the resumer here while RUNNING is still held; the
    // spawn wrapper notifies from its finally hook after RUNNING is cleared.
    auto_retry && transient
}

#[cfg(test)]
static BT163_TEST_HOLD_AFTER_STARTUP_ERROR: AtomicBool = AtomicBool::new(false);

/// BT #161/#164: collector-gate refusals use the shared memory-only status
/// reason so `_progress.json` stays byte-identical under maintenance/pause.

/// Current backfill progress (in-memory, falls back to the on-disk checkpoint).
pub fn current_progress(data_root: &str) -> BackfillProgress {
    if let Some(progress) =
        <CandleProgressStore as crate::backfill_util::ProgressStore>::cached_progress(&PROGRESS, data_root)
    {
        return progress;
    }
    load_progress(data_root)
}

/// Current durable updater state: the serialized snapshot plus newer atomic
/// coordinate records. Active workers share a memory projection; restart and
/// status reads reconstruct it from disk.
pub fn current_update_progress(data_root: &str) -> UpdateProgress {
    parallel_update::load(data_root).unwrap_or_default()
}

/// Retry interrupted journal cleanup at boot, even for a finished campaign.
/// Sync the existing snapshot without rewriting it or folding current records.
pub fn cleanup_update_journals_at_startup(data_root: &str) {
    let checkpoint = parallel_update::checkpoint_lock(data_root);
    let _guard = checkpoint.lock().unwrap();
    let cleanup = || -> Result<()> {
        let path = update_progress_path(data_root);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let progress: UpdateProgress = serde_json::from_reader(&file)?;
        // An old backfill overwrite left an empty checkpoint that no campaign
        // owns. Keep the bytes but move them aside so readers stop reporting a
        // corrupt checkpoint. Real scope-blocked/progress files never match.
        if progress.campaign_id.is_empty()
            && progress.updated_at.is_empty()
            && progress.denominator.is_none()
            && progress.frozen_work_ref.is_empty()
            && progress.total == 0
            && progress.done == 0
            && !progress.coordinate_checkpoint
            && progress.scope_blocks.is_empty()
        {
            drop(file);
            let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let mut target = dir.join(format!("_update.legacy-backfill-quarantined.{stamp}.json"));
            let mut suffix = 1;
            while target.exists() {
                target = dir.join(format!(
                    "_update.legacy-backfill-quarantined.{stamp}.{suffix}.json"
                ));
                suffix += 1;
            }
            std::fs::rename(&path, &target)?;
            crate::backfill_util::sync_parent(&path)?;
            tracing::warn!(
                quarantined = %target.display(),
                "empty legacy backfill _update.json quarantined at startup"
            );
            return Ok(());
        }
        file.sync_all()?;
        crate::backfill_util::sync_parent(&path)?;
        parallel_update::cleanup_obsolete(data_root, &progress.campaign_id);
        Ok(())
    };
    if let Err(error) = cleanup() {
        tracing::warn!(
            error_class = "update_journal_cleanup_failed", %error,
            "candle update startup journal cleanup deferred"
        );
    }
}

pub(crate) fn recover_manual_retry(
    data_root: &str,
    native_key: &str,
    retry_id: &str,
) -> crate::coordinate_retry::NativeRetryRecovery {
    let path = update_progress_path(data_root);
    let Ok(bytes) = std::fs::read(path) else {
        return crate::coordinate_retry::NativeRetryRecovery::Unknown;
    };
    let Ok(progress) = serde_json::from_slice::<UpdateProgress>(&bytes) else {
        return crate::coordinate_retry::NativeRetryRecovery::Unknown;
    };
    let Some(state) = progress.coordinates.get(native_key) else {
        return crate::coordinate_retry::NativeRetryRecovery::BeforeIntent;
    };
    let attempts_ls = u64::from(state.ls_attempts);
    let attempts_kis = u64::from(state.kis_attempts);
    if state.manual_retry_id.as_deref() == Some(retry_id) {
        return crate::coordinate_retry::NativeRetryRecovery::Active {
            attempts_ls,
            attempts_kis,
            not_before: state.next_retry_at.clone(),
        };
    }
    if state.last_manual_retry_id.as_deref() == Some(retry_id) {
        return crate::coordinate_retry::NativeRetryRecovery::Terminal {
            complete: state.coverage_state.is_complete()
                && state.coverage_state != UpdateCoverageState::TargetRemoved,
            attempts_ls,
            attempts_kis,
            not_before: state.next_retry_at.clone(),
        };
    }
    crate::coordinate_retry::NativeRetryRecovery::BeforeIntent
}

tokio::task_local! { static KIS_PAGE_CHECKPOINT: PathBuf; }

fn save_update_progress_blocking(data_root: &str, progress: &UpdateProgress) -> Result<()> {
    let checkpoint = parallel_update::checkpoint_lock(data_root);
    let _guard = checkpoint.lock().unwrap();
    // Manual retry also transitions a previously settled coordinate through
    // inflight. Its counts must be projected, never incremented a second time.
    let mut projected;
    let progress = if progress.coordinate_checkpoint {
        projected = progress.clone();
        let tasks = if progress.frozen_tasks.is_empty() {
            crate::candle_due::thaw_work(data_root, &progress.frozen_work_ref)?
        } else {
            progress.frozen_tasks.clone()
        };
        parallel_update::project(&mut projected, &tasks);
        &projected
    } else {
        progress
    };
    let encoded = serde_json::to_string(progress).context("serialize candle update progress")?;
    crate::backfill_util::write_atomic(&update_progress_path(data_root), &encoded)?;
    parallel_update::cleanup_obsolete(data_root, &progress.campaign_id);
    Ok(())
}

fn save_update_progress(data_root: &str, progress: &UpdateProgress) -> Result<()> {
    if let Ok(result) = KIS_PAGE_CHECKPOINT.try_with(|path| {
        crate::backfill_util::write_atomic(path, &serde_json::to_string(progress)?)
    }) {
        return result;
    }
    if let Some(result) = parallel_update::save_worker(data_root, progress) {
        return result;
    }
    save_update_progress_blocking(data_root, progress)
}

/// BT #147: task-local context is sampled before `spawn_blocking`; checkpoint
/// projection, full-snapshot serialization and fsync run on the blocking pool.
async fn save_update_progress_async(data_root: &str, progress: &UpdateProgress) -> Result<()> {
    if let Ok(path) = KIS_PAGE_CHECKPOINT.try_with(Clone::clone) {
        let progress = progress.clone();
        return tokio::task::spawn_blocking(move || -> Result<()> {
            crate::backfill_util::write_atomic(&path, &serde_json::to_string(&progress)?)
        })
        .await
        .map_err(|error| anyhow!("save_update_progress_blocking_failed: {error}"))?;
    }
    if let Some(result) = parallel_update::save_worker_async(data_root, progress).await {
        return result;
    }
    let data_root = data_root.to_owned();
    let progress = progress.clone();
    tokio::task::spawn_blocking(move || save_update_progress_blocking(&data_root, &progress))
        .await
        .map_err(|error| anyhow!("save_update_progress_blocking_failed: {error}"))?
}

fn update_session(venue: &str) -> &'static str {
    match normalize_venue(venue) {
        "nxt" => "NX",
        "unified" => "UN",
        _ => "J",
    }
}

fn is_daily_family(period: &str) -> bool {
    period == "D" || minute_ncnt(period).is_some()
}

fn decision_kind(decision: &crate::candle_due::Decision) -> &'static str {
    match decision {
        crate::candle_due::Decision::Due { .. } => "due",
        crate::candle_due::Decision::Forming { .. } => "forming",
        crate::candle_due::Decision::BoundaryWaitCalendar { .. } => "wait",
        crate::candle_due::Decision::NotExpected { .. } => "closed",
    }
}

/// "venue:code:period" 진행 키가 이번 런의 실제 백필 레그 집합 안인가.
/// force 재큐(retain)와 `done` 산출이 같은 판정을 쓰는 단일 지점이다.
fn backfill_key_in_scope(key: &str, legs: &HashSet<String>) -> bool {
    legs.contains(key)
}

/// 진행 보고의 `done` = **이번 런 레그 집합 안의** completed 키 수.
///
/// 종전에는 `completed.len()`(역대 전 범위 누적)을 그대로 실어 1m 전용 런에서
/// `done=15,402 > total=8,736`(2026-08-03 incident) 같은 이상치가 났다 — 범위로
/// 스코프해야 `done ≤ total` 이 항상 성립하고 진행 파일이 사고를 가리지 않는다.
fn scoped_done_count(completed: &HashSet<String>, legs: &HashSet<String>) -> usize {
    completed.intersection(legs).count()
}

// A partial manual run cannot consume the pending full-market reload. Keys
// outside the runtime cross product stay untouched and the symbol stays queued.
fn apply_reseed_scope(progress: &mut BackfillProgress, reseed: &BTreeSet<String>, venues: &[String], periods: &[String], applied: &BTreeSet<String>) -> BTreeSet<String> {
    let keys: BTreeSet<String> = venues.iter().flat_map(|venue| reseed.iter().flat_map(move |code|
        periods.iter().map(move |period| format!("{venue}:{code}:{period}"))))
        .filter(|key| !applied.contains(key)).collect();
    progress.completed.retain(|key| !keys.contains(key));
    progress.minute_settled.retain(|key| !keys.contains(key));
    keys
}
fn reseed_finished_for_scope(reseed: &BTreeSet<String>, venues: &[String], periods: &[String]) -> BTreeSet<String> {
    if ["krx", "nxt"].iter().all(|v| venues.iter().any(|x| x==v))
        && parse_periods_arg(None).iter().all(|p| periods.contains(p)) { reseed.clone() } else { BTreeSet::new() }
}

#[cfg(test)]
async fn run_backfill(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
) {
    run_backfill_mode(state, venues, periods, throttle_ms, force, true, None).await;
}

/// `auto_retry_startup`: checkpoint resumes (#139/#68/#141 and their resumer
/// retries) may re-arm a bounded retry. Manual API starts and reseed ticks pass
/// false: their request scope/force is external, so a checkpoint-scoped retry
/// would silently change what the caller asked for. They still record
/// `last_error` for the status API and the operator/reseed tick to act on.
///
/// Returns true when a transient auto-retry failure was recorded and the
/// resumer must be notified after RUNNING is released.
async fn run_backfill_mode(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
    auto_retry_startup: bool,
    pre_admitted_collector: Option<collection_gate::Writer>,
) -> bool {
    let _maintenance_writer = match pre_admitted_collector {
        Some(writer) => {
            crate::backfill_util::clear_memory_startup_error(
                &state.data_root,
                crate::backfill_util::StartupTask::KrBackfill,
            );
            writer
        }
        None => match collection_gate::collector(&state.data_root) {
            Ok(writer) => {
                crate::backfill_util::clear_memory_startup_error(
                    &state.data_root,
                    crate::backfill_util::StartupTask::KrBackfill,
                );
                writer
            }
            Err(error) => {
                // No collector admission means maintenance/pause/shutdown owns the
                // checkpoint contract right now. Do not touch _progress.json; leave
                // any armed resumer slot exactly as it was. Expose the refusal via
                // status-only last_error (#161/#164).
                let reason = format!("collector: {error:#}");
                let changed = crate::backfill_util::record_memory_startup_error(
                    &state.data_root,
                    crate::backfill_util::StartupTask::KrBackfill,
                    &reason,
                );
                if changed {
                    tracing::warn!("candle backfill: collector admission deferred: {error:#}");
                }
                return false;
            }
        },
    };
    let _ledger_permit = match crate::series_ledger_store::runtime_write(&state.data_root) {
        Ok(permit) => permit,
        Err(error) => {
            // Type-based only: an unregistered root (OwnerMismatch) or any other
            // durable store error must stop at once, never enter the retry loop.
            let transient = error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy;
            let error = anyhow::Error::new(error);
            let reason = format!("runtime_write: {error:#}");
            tracing::warn!("candle writer admission pending: {error}");
            return record_backfill_startup_error(
                &state.data_root,
                &reason,
                transient,
                auto_retry_startup,
            );
        }
    };
    let symbols: Vec<Symbol> = match load_target_symbols(&state.data_root) {
        Ok(loaded) => loaded.symbols,
        Err(error) => {
            let transient = crate::candle_wal::is_transient_read_contention(&error)
                || common_engine::is_generation_busy_error(&error);
            let reason = format!("load_target_symbols: {error:#}");
            tracing::warn!("candle backfill: collection targets unavailable; skipping this run: {error:#}");
            return record_backfill_startup_error(
                &state.data_root,
                &reason,
                transient,
                auto_retry_startup,
            );
        }
    };
    let mut progress = load_progress(&state.data_root);
    apply_backfill_releases(&state.data_root, &mut progress.basis_markers, true);
    // BT-C3-F1: 목록→전체 전환으로 새로 든 종목은 완료 키를 지워 처음부터 다시 받는다
    // (전환 직전 대상이던 종목의 키는 건드리지 않는다). 지운 상태를 영속한 뒤에만 대기를 비운다.
    match crate::collection_targets::reseed_pending(&state.data_root, crate::collection_targets::Market::Kr) {
        Ok(reseed) if !reseed.is_empty() => {
            let outcome = (|| -> Result<()> {
                let applied = crate::collection_targets::reseed_applied_keys(&state.data_root)?;
                let keys = apply_reseed_scope(&mut progress, &reseed, &venues, &periods, &applied);
                // Record keys only AFTER the cleared checkpoint is durable and
                // BEFORE fetching. A later full run preserves partial-run work.
                crate::backfill_util::write_atomic(&progress_path(&state.data_root), &serde_json::to_string(&progress)?)?;
                *PROGRESS.lock().unwrap() = Some((state.data_root.clone(), progress.clone()));
                crate::collection_targets::mark_reseed_keys(&state.data_root, keys)?;
                crate::collection_targets::finish_reseed(&state.data_root, crate::collection_targets::Market::Kr,
                    &reseed_finished_for_scope(&reseed, &venues, &periods))
            })();
            if let Err(error) = outcome {
                let transient = crate::candle_wal::is_transient_read_contention(&error)
                    || common_engine::is_generation_busy_error(&error);
                let reason = format!("reseed: {error:#}");
                tracing::warn!("candle backfill: reseed finish pending: {error:#}");
                return record_backfill_startup_error(
                    &state.data_root,
                    &reason,
                    transient,
                    auto_retry_startup,
                );
            }
            tracing::info!("candle backfill: reseeding {} newly targeted symbols", reseed.len());
        }
        Ok(_) => {}
        Err(error) => tracing::warn!("candle backfill: reseed pending unreadable: {error:#}"),
    }
    // Errors are per-run — start the count from zero so "errors: 0" means THIS run.
    progress.errors = 0;
    // "venue:code:period" 키가 **이번 런의 venues×periods 범위** 안인가. force 재큐와
    // `done` 산출이 같은 판정([`backfill_key_in_scope`])을 쓴다.
    let mut legs = HashSet::new();
    for venue in &venues {
        for symbol in &symbols {
            for period in &periods {
                if kr_minute_leg_admitted(&state.data_root, venue, &symbol.code, period) {
                    legs.insert(completed_key(venue, &symbol.code, period));
                }
            }
        }
    }
    // Forced recovery (?force=true): drop completed AND settled checkpoints for
    // every key inside the REQUESTED venues×periods, so the crawl re-fetches the
    // full range (t8452/t8451) even for keys an earlier run finished — the way to
    // repair a hole (e.g. krx 1m frozen at 07-10) without deleting files by hand.
    // Keys outside the requested scope keep their checkpoints untouched.
    if force {
        let before = progress.completed.len();
        progress.completed.retain(|k| !backfill_key_in_scope(k, &legs));
        progress.minute_settled.retain(|k| !backfill_key_in_scope(k, &legs));
        tracing::info!(
            "candle backfill: force re-queued {} completed keys (venues={venues:?}, periods={periods:?})",
            before - progress.completed.len()
        );
    }
    // Re-queue implausible minute completions: earlier runs marked a symbol
    // completed even when the LS fetch was rate-limited into an empty/truncated
    // result, so resume skipped the shallow store forever (the recurring
    // "완료됐는데 얕음" incident). Trust a completed minute key when a previous run
    // SETTLED it (its Ok reached the genuine end of history / genuine-empty, so
    // genuinely short or empty symbols don't get re-fetched every run forever) or
    // when its on-disk store is plausibly deep — but a STALE store (newest bar
    // > MINUTE_STORE_MAX_STALE_DAYS old) is re-queued even when settled: the
    // settled certification is only valid for the history end as of fetch time.
    let today = crate::util::today_kst_date();
    let before = progress.completed.len();
    let settled = &progress.minute_settled;
    progress.completed.retain(|key| {
        if !backfill_key_in_scope(key, &legs) {
            return true;
        }
        let mut parts = key.splitn(3, ':');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(venue), Some(code), Some(period)) => match minute_ncnt(period) {
                Some(ncnt) => {
                    !minute_store_stale(&state.data_root, venue, period, code, today)
                        && (settled.contains(key)
                            || minute_store_plausibly_complete(
                                &state.data_root,
                                venue,
                                period,
                                code,
                                ncnt,
                                today,
                            ))
                }
                None => true,
            },
            _ => true,
        }
    });
    if before != progress.completed.len() {
        tracing::info!(
            "candle backfill: re-queued {} implausible/stale minute completions",
            before - progress.completed.len()
        );
    }
    progress.running = true;
    progress.paused_resume_pending = false;
    progress.startup_retry_pending = false;
    progress.startup_retry_attempts = 0;
    progress.startup_retry_next_at = None;
    progress.last_error = None;
    progress.periods = periods.clone();
    progress.venues = venues.clone();
    progress.throttle_ms = throttle_ms;
    progress.started_at = Utc::now().to_rfc3339();
    progress.finished_at = None;
    sync_backfill_progress_counts(&mut progress, &legs);
    save_progress(&state.data_root, &progress);

    const NXT_SKIP_FLUSH_BATCH: usize = 256;
    let mut pending_nxt_skips = 0;
    let mut unsaved_legs = 0usize;
    let mut last_flush = std::time::Instant::now();
    let mut paused_break = false;
    let cap = collection_gate::cap();
    let throttle = std::time::Duration::from_millis(throttle_ms);
    let mut inflight = futures::stream::FuturesUnordered::new();
    'collect: for venue in &venues {
        for symbol in &symbols {
            for period in &periods {
                if collection_gate::is_shutting_down(&state.data_root) { break 'collect; }
                if collection_gate::automatic_collection_paused(&state.data_root) { paused_break = true; break 'collect; }
                apply_backfill_releases(&state.data_root, &mut progress.basis_markers, true);
                let key = completed_key(venue, &symbol.code, period);
                if !backfill_key_in_scope(&key, &legs) || progress.completed.contains(&key)
                    || progress.basis_markers.contains_key(&key)
                    || !kr_minute_leg_admitted(&state.data_root, venue, &symbol.code, period)
                {
                    continue;
                }
                // NXT 로스터 게이트 — 거래소 원천 명단(개장~covers_to) 밖 코드는 NXT
                // 축에 체결이 존재한 적이 없으므로 LS 를 부르지 않는다(명단 밖
                // 3,365종목 × 주기의 헛 콜 제거). 스토어에 행이 이미 있으면 실데이터가
                // 우선이라 게이트를 타지 않고, 로스터 부재/노후 시(NoRoster) 기존
                // 동작 그대로다. completed 에는 넣되 **minute_settled 에는 넣지
                // 않는다** — 로스터가 자라면(신규 편입) 재큐/force 로 재방문 가능해야 한다.
                if normalize_venue(venue) == "nxt"
                    && series_file_state(&state.data_root, venue, &symbol.code, period)
                        != SeriesFileState::HasBytes
                    && matches!(
                        nxt_roster_verdict(&state.data_root, &symbol.code),
                        NxtRosterVerdict::NotListed { .. }
                    )
                {
                    progress.done += usize::from(backfill_key_in_scope(&key, &legs));
                    progress.completed.insert(key);
                    pending_nxt_skips += 1;
                    if pending_nxt_skips == NXT_SKIP_FLUSH_BATCH {
                        save_progress(&state.data_root, &progress);
                        pending_nxt_skips = 0;
                    }
                    continue;
                }
                // 유한 병렬: 슬롯·좌표 락은 레그 안(backfill_symbol_period)에서 잡으므로
                // 정기 갱신(parallel_update)과 같은 수집 한도를 공유한다.
                while inflight.len() >= cap {
                    let finished = futures::StreamExt::next(&mut inflight).await.expect("inflight leg");
                    apply_backfill_leg(&state.data_root, &mut progress, finished);
                    unsaved_legs += 1;
                    flush_backfill_progress(&state.data_root, &progress, &mut unsaved_legs, &mut last_flush, false).await;
                }
                // 국장 정기 갱신이 돌면 레그 경계에서 양보한다(미장 NB1 과 같은 규칙).
                // 양보 전에 inflight 를 전부 배출한다: 미폴링 FuturesUnordered 가 슬롯·좌표
                // 락·Writer 를 쥔 채 멈추면 정기 갱신과 교착한다(BT #137).
                if crate::backfill_util::regular_update_active("kr", &state.data_root) {
                    while let Some(finished) = futures::StreamExt::next(&mut inflight).await {
                        apply_backfill_leg(&state.data_root, &mut progress, finished);
                        unsaved_legs += 1;
                        flush_backfill_progress(&state.data_root, &progress, &mut unsaved_legs, &mut last_flush, false).await;
                    }
                    if collection_gate::is_shutting_down(&state.data_root) { break 'collect; }
                    if collection_gate::automatic_collection_paused(&state.data_root) { paused_break = true; break 'collect; }
                    crate::backfill_util::yield_to_regular_update("kr", &state.data_root, "backfill").await;
                }
                if collection_gate::is_shutting_down(&state.data_root) { break 'collect; }
                if collection_gate::automatic_collection_paused(&state.data_root) { paused_break = true; break 'collect; }
                // 레그 직전 판정(§3.3): 런 도중 빠진 종목은 부르지 않는다. 완료로 찍지
                // 않는다 — 다시 추가하면 같은 키가 이어 받는다.
                if kr_leg_removed(&state.data_root, &symbol.code).is_some() {
                    remove_kis_backfill_checkpoint(&state.data_root, &key);
                    continue;
                }
                progress.current = key.clone();
                progress.updated_at = Utc::now().to_rfc3339();
                let state_ref = &state;
                let (venue, code, period) = (venue.clone(), symbol.code.clone(), period.clone());
                inflight.push(async move {
                    let result = backfill_symbol_period(state_ref, &venue, &code, &period).await;
                    if !throttle.is_zero() {
                        tokio::select! {
                            _ = collection_gate::wait_for_shutdown(&state_ref.data_root) => {}
                            _ = tokio::time::sleep(throttle) => {}
                        }
                    }
                    (key, period, result)
                });
            }
        }
    }
    while let Some(finished) = futures::StreamExt::next(&mut inflight).await {
        apply_backfill_leg(&state.data_root, &mut progress, finished);
        unsaved_legs += 1;
        flush_backfill_progress(&state.data_root, &progress, &mut unsaved_legs, &mut last_flush, false).await;
    }
    drop(inflight);
    apply_backfill_releases(&state.data_root, &mut progress.basis_markers, true);
    sync_backfill_progress_counts(&mut progress, &legs);

    if collection_gate::is_shutting_down(&state.data_root) {
        // 이어 받을 수 있도록 running 은 그대로 두고 지금까지의 완료 키만 남긴다.
        if unsaved_legs > 0 || pending_nxt_skips > 0 {
            save_progress(&state.data_root, &progress);
        }
        return false;
    }
    progress.running = false;
    progress.current = String::new();
    if paused_break || collection_gate::automatic_collection_paused(&state.data_root) && progress.done < progress.total {
        // BT #68: 일시정지는 끝이 아니다. finished_at 으로 영구 종결하지 않고
        // 재개 대기로 남겨 collection_gate 가 풀리면 감시 태스크가 이어 받는다.
        progress.finished_at = None;
        progress.paused_resume_pending = true;
    } else {
        progress.paused_resume_pending = false;
        progress.finished_at = Some(Utc::now().to_rfc3339());
    }
    save_progress(&state.data_root, &progress);
    false
}

/// BT #68: batched checkpoint write — every `BACKFILL_FLUSH_BATCH` legs or
/// `BACKFILL_FLUSH_INTERVAL`, off the async worker threads.
const BACKFILL_FLUSH_BATCH: usize = 32;
const BACKFILL_FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

async fn flush_backfill_progress(
    data_root: &str,
    progress: &BackfillProgress,
    unsaved: &mut usize,
    last_flush: &mut std::time::Instant,
    force: bool,
) {
    if *unsaved == 0
        || !(force || *unsaved >= BACKFILL_FLUSH_BATCH || last_flush.elapsed() >= BACKFILL_FLUSH_INTERVAL)
    {
        return;
    }
    let snapshot = progress.clone();
    let root = data_root.to_string();
    if tokio::task::spawn_blocking(move || save_progress(&root, &snapshot)).await.is_err() {
        tracing::warn!("candle backfill: checkpoint flush task failed");
    }
    *unsaved = 0;
    *last_flush = std::time::Instant::now();
}

fn sync_backfill_progress_counts(progress: &mut BackfillProgress, legs: &HashSet<String>) {
    let held = progress
        .basis_markers
        .keys()
        .filter(|key| legs.contains(*key))
        .count();
    progress.total = legs.len().saturating_sub(held);
    progress.done = scoped_done_count(&progress.completed, legs);
}

fn remove_kis_backfill_checkpoint(root: &str, key: &str) {
    let hash = crate::util::sha256_hex(key.as_bytes());
    let path = store_dir(root).join("kis-backfill").join(format!("{hash}.json"));
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "KIS backfill checkpoint cleanup failed"),
    }
}

fn apply_backfill_leg(
    root: &str,
    progress: &mut BackfillProgress,
    (key, period, result): (String, String, Result<usize>),
) {
    match result {
        Ok(_) => {
            // A minute Ok now certifies the fetch reached the genuine end of
            // history (or genuine-empty) — remember it across runs so the depth
            // re-queue stops peeling this key.
            if minute_ncnt(&period).is_some() {
                progress.minute_settled.insert(key.clone());
            }
            progress.basis_markers.remove(&key);
            if progress.completed.insert(key) {
                progress.done += 1;
            }
        }
        Err(err) if err.is::<MinuteCollectionUnavailable>() => {}
        // A shutdown stops the walk; the leg stays resumable, it did not fail.
        Err(err) if err.is::<collection_gate::ShuttingDown>() => {}
        // A basis hold is a manual-reimport hold, not a failed leg count.
        Err(err) if err.is::<BackfillBasisHold>() => {
            if let Some(hold) = err.downcast_ref::<BackfillBasisHold>() {
                clear_backfill_release_for(
                    root,
                    &hold.state.venue,
                    &hold.state.symbol,
                    &hold.state.timeframe,
                );
                progress
                    .basis_markers
                    .insert(hold.key.clone(), hold.state.clone());
            }
            let reason = format!("{err:#}");
            tracing::warn!(coordinate = %key, period = %period, error = %reason, "candle backfill leg held for manual reimport");
            progress.last_error = Some(format!("{key}: {reason}"));
        }
        Err(err) => {
            progress.errors += 1;
            let reason = format!("{err:#}");
            tracing::warn!(coordinate = %key, period = %period, error = %reason, "candle backfill leg failed");
            let entry = format!("{key}: {reason}");
            progress.last_error = Some(entry.clone());
            progress.recent_errors.push(entry);
            let excess = progress.recent_errors.len().saturating_sub(BACKFILL_RECENT_ERRORS);
            progress.recent_errors.drain(..excess);
        }
    }
    progress.updated_at = Utc::now().to_rfc3339();
}

/// Kick off the slow all-symbols backfill in the background. Returns false if a
/// backfill run is already in progress (`RUNNING` is backfill-vs-backfill mutual
/// exclusion only — the daily updater runs independently; same-file safety comes
/// from the per-file locks in `merge_write`). `force=true` re-queues even
/// completed/settled keys within the requested venues×periods (recovery).
pub fn spawn_backfill(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
) -> bool {
    spawn_backfill_mode(state, venues, periods, throttle_ms, force, true)
}

/// Manual API/re-seed start: the request's venues/periods/throttle/force stay
/// authoritative. A transient startup failure is recorded in `last_error` but is
/// not replayed from the older checkpoint scope; the caller (HTTP response or
/// the 30-second reseed tick) remains the retry owner.
pub(crate) fn spawn_backfill_external(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
) -> bool {
    spawn_backfill_mode(state, venues, periods, throttle_ms, force, false)
}

/// BT #161: HTTP start outcome that distinguishes a running lock from a
/// paused/maintenance gate refusal before spawning the worker.
pub(crate) fn start_backfill_external_status(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
) -> crate::backfill_util::StartOutcome {
    if let Some(reason) = collection_gate::gate_refusal(&state.data_root) {
        return crate::backfill_util::StartOutcome::GateRefused(reason);
    }
    if spawn_backfill_mode(state, venues, periods, throttle_ms, force, false) {
        crate::backfill_util::StartOutcome::Started
    } else {
        crate::backfill_util::StartOutcome::AlreadyRunning
    }
}

fn spawn_backfill_mode(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
    auto_retry_startup: bool,
) -> bool {
    spawn_backfill_mode_with_collector(
        state,
        venues,
        periods,
        throttle_ms,
        force,
        auto_retry_startup,
        None,
    )
}

fn spawn_backfill_mode_with_collector(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    force: bool,
    auto_retry_startup: bool,
    pre_admitted_collector: Option<collection_gate::Writer>,
) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "kr_backfill");
    let data_root = state.data_root.clone();
    crate::backfill_util::spawn_exclusive_with_finally(
        &RUNNING,
        async move {
            let wake_resumer = run_backfill_mode(
                state,
                venues,
                periods,
                throttle_ms,
                force,
                auto_retry_startup,
                pre_admitted_collector,
            )
            .await;
            // BT #163: hold RUNNING while `_maintenance_writer` drops and fires
            // Writer::drop's notify_waiters, so the resumer only wakes from the
            // post-clear notification below.
            #[cfg(test)]
            if wake_resumer && BT163_TEST_HOLD_AFTER_STARTUP_ERROR.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            wake_resumer
        },
        move |wake_resumer| {
            // BT #163: the resumer must see RUNNING=false when it services the
            // retry slot, so notify only after spawn_exclusive cleared the flag.
            if wake_resumer {
                collection_gate::changed(&data_root).notify_waiters();
            }
        },
    )
}

/// BT-C3-F1: 목록→전체 전환으로 새로 든 종목을 기존 KIS 백필 캠페인으로 즉시 다시 받는다
/// (전 거래소·전 주기, 기동 재개와 같은 기본값). 이미 돌고 있으면 false — 재적재 30초 틱이
/// 잠금이 빌 때 다시 부른다.
pub(crate) fn start_reseed_backfill(state: Arc<EngineState>) -> bool {
    spawn_backfill_external(state, parse_venues("krx,nxt"), parse_periods_arg(None), 0, false)
}

/// True while a BACKFILL run is in flight. The daily updater no longer holds
/// `RUNNING`, so this reports backfill activity only.
pub fn is_running() -> bool {
    <CandleProgressStore as crate::backfill_util::ProgressStore>::is_running(&RUNNING)
}

/// Map a watch-bot `signal_timeframe` to a stored period code, or None for
/// timeframes we do not persist (minute bars).
pub fn period_for_timeframe(timeframe: &str) -> Option<&'static str> {
    match timeframe.trim().to_lowercase().as_str() {
        "d" | "1d" | "day" | "daily" => Some("D"),
        "w" | "1w" | "week" | "weekly" => Some("W"),
        "m" | "1mo" | "month" | "monthly" => Some("M"),
        "y" | "1y" | "year" | "yearly" => Some("Y"),
        _ => None,
    }
}

/// Aggregate 1-minute bars into `minutes`-minute bars, bucketing by the bar `ts`
/// (KST-wall-clock-minute UTC epoch, so 15m buckets align to 09:00/09:15/… KST).
/// Input must be sorted ascending by `ts`. `minutes<=1` returns a copy unchanged.
pub fn aggregate_minute_bars(bars: &[Candle], minutes: u32) -> Vec<Candle> {
    aggregate_minute_labels(bars, minutes, false)
}

/// Domestic stored minutes (LS and normalized KIS) carry interval-end labels.
/// Keep the right boundary in its bucket and emit the bucket's end label.
pub(crate) fn aggregate_stored_minutes(bars: &[Candle], minutes: u32) -> Vec<Candle> {
    aggregate_minute_labels(bars, minutes, true)
}

fn aggregate_minute_labels(bars: &[Candle], minutes: u32, end_label: bool) -> Vec<Candle> {
    use crate::minute_backing::{aggregate_minutes, MinuteLabel};
    aggregate_minutes(bars, minutes, if end_label { MinuteLabel::End } else { MinuteLabel::Start })
}

/// 그 축·주기의 **스토어 파일 상태**. 응답의 `empty_reason` 이 "우리가 아직 적재한
/// 적이 없다"와 "적재를 돌렸는데 0행이 왔다"를 구분하려면 행 수만으로는 부족하고
/// 파일 자체의 존재 여부가 필요하다.
///
/// 백필/갱신기는 **LS 가 0행을 주면 파일을 아예 쓰지 않는다**(`refresh_one` 의
/// `bars.is_empty()` 조기 반환). 그래서 "파일이 있는데 0바이트"는 백필이 그 코드를
/// 방문했고 빈 결과를 확정했다는 흔적이고, "파일이 없다"는 방문조차 안 했다는 뜻이다.
/// 두 경우에 같은 문장을 쓰면 화면이 거짓을 말한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesFileState {
    /// 그 축·주기의 CSV 가 없다 — 아직 적재 대상이 된 적이 없다.
    Missing,
    /// CSV 는 있는데 내용이 없다 — 적재를 시도했고 0행을 받았다.
    EmptyFile,
    /// CSV 에 내용이 있다(창 필터로 응답이 비었을 수는 있다).
    HasBytes,
}

/// 이 타임프레임이 실제로 읽는 **스토어 period 후보들**(우선순위 순).
/// 분봉은 정확한 주기 파일이 없으면 1m 기반 집계로 내려가므로 둘 다 후보다.
fn store_period_candidates(timeframe: &str) -> Vec<String> {
    if let Some(ncnt) = minute_ncnt(timeframe) {
        if ncnt == 1 {
            return vec!["1m".to_string()];
        }
        return vec![format!("{ncnt}m"), "1m".to_string()];
    }
    period_for_timeframe(timeframe)
        .map(|p| vec![p.to_string()])
        .unwrap_or_default()
}

/// Match the API's actual source: unified W/M/Y are official UN files;
/// unified D/minute still use the stronger state of the merged KRX/NXT axes.
pub fn series_file_state(
    data_root: &str,
    venue: &str,
    code: &str,
    timeframe: &str,
) -> SeriesFileState {
    let normalized = normalize_venue(venue);
    let venues: &[&str] = if normalized == "unified"
        && !matches!(period_for_timeframe(timeframe), Some("W" | "M" | "Y"))
    {
        &["krx", "nxt"]
    } else {
        std::slice::from_ref(&normalized)
    };
    let mut best = SeriesFileState::Missing;
    for v in venues {
        for period in store_period_candidates(timeframe) {
            match std::fs::metadata(csv_path(data_root, v, &period, code)) {
                Ok(meta) if meta.len() > 0 => return SeriesFileState::HasBytes,
                Ok(_) => best = SeriesFileState::EmptyFile,
                Err(_) => {}
            }
        }
    }
    best
}

// ---------------------------------------------------------------------------
// NXT 로스터 게이트 (A1)
//
// `candle-store/nxt/_roster.json` — 거래소(넥스트레이드) 공개 일별 원천 356거래일
// (개장 2025-03-04~covers_to)에서 만든 "한 번이라도 체결이 집계된 종목" 명단
// (scripts/nxt-roster-build.py 가 매일 재생성). LS t8451 exchgubun=N 은 현재 편입
// 종목만 서빙하므로, 명단 **밖** 코드는 NXT 축에 체결이 존재한 적이 없다는 **단정
// 가능한** 근거다 — 그 코드들의 LS 콜은 전부 헛 콜(rsp_cd 00000 + 0행)이었다.
// ---------------------------------------------------------------------------

/// NXT 로스터 판정 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NxtRosterVerdict {
    /// 명단 안 — NXT 체결 이력이 있(었)다. 게이트를 타지 않는다.
    Listed,
    /// 명단 밖 — 개장~`covers_to` 전 거래일 기준 NXT 체결이 없다.
    /// `covers_to` 이후 상장·신규 편입 가능성은 판정에 포함되지 않으므로
    /// 소비자는 그 한계를 함께 고지해야 한다.
    NotListed { covers_to: String, age_days: i64 },
    /// 로스터 파일이 없다/파싱 불가/너무 낡음 — **게이트를 조용히 끈다**
    /// (로스터 부재가 장애가 되면 안 된다). 기존 동작 그대로.
    NoRoster,
}

/// 로스터 인덱스(파싱 결과). 캐시 값.
struct RosterIndex {
    covers_to: String,
    codes: HashSet<String>,
    /// Codes that traded on the roster's latest covered date. Historical
    /// membership is evidence for old coverage, not authority for new writes.
    current_codes: HashSet<String>,
}

/// 로스터가 이보다 낡으면(NoRoster 강등) 게이트를 끈다 — 아카이버가 죽었을 때
/// covers_to 이후 신규 편입 종목이 영구히 axis_empty 로 오판되는 것의 상한.
/// 일일 파이프(scripts/nxt-archive-daily.py)가 정상일 때 나이는 ≤ 1 거래일이다.
const NXT_ROSTER_MAX_AGE_DAYS: i64 = 7;

/// 캐시 엔트리: (mtime, len, 파싱된 인덱스).
type RosterCacheEntry = (SystemTime, u64, Arc<RosterIndex>);

/// mtime+len 키 캐시 — 호출마다 stat 만 하고, 파일이 바뀔 때만 재파싱한다.
/// **경로 키 맵**이라 테스트의 temp-dir 로스터가 전역 상태를 공유하지 않는다
/// (전역 상태 공유로 인한 간헐 실패 전례 2회 대응).
static NXT_ROSTER: LazyLock<Mutex<HashMap<PathBuf, RosterCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 노후 로스터 warn 을 하루 1회로 묶는다(갱신기 루프가 종목마다 부르므로).
static NXT_ROSTER_STALE_WARNED: Mutex<Option<NaiveDate>> = Mutex::new(None);

fn nxt_roster_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("nxt").join("_roster.json")
}

fn load_roster_index(path: &Path) -> Option<Arc<RosterIndex>> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?;
    let len = meta.len();
    if let Some((m, l, idx)) = NXT_ROSTER.lock().unwrap().get(path) {
        if *m == mtime && *l == len {
            return Some(idx.clone());
        }
    }
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let covers_to = value.get("covers_to")?.as_str()?.trim().to_string();
    let raw_codes = value.get("codes")?.as_object()?;
    let codes: HashSet<String> = raw_codes.keys().map(|k| k.trim().to_string()).collect();
    let current_codes: HashSet<String> = raw_codes
        .iter()
        .filter(|(_, evidence)| {
            evidence.get("last").and_then(serde_json::Value::as_str) == Some(covers_to.as_str())
        })
        .map(|(code, _)| code.trim().to_string())
        .collect();
    if covers_to.is_empty() || codes.is_empty() {
        return None; // 빈/이상 로스터로 단정하지 않는다 → NoRoster
    }
    let idx = Arc::new(RosterIndex {
        covers_to,
        codes,
        current_codes,
    });
    NXT_ROSTER
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), (mtime, len, idx.clone()));
    Some(idx)
}

/// 순수 판정(오늘 주입) — 테스트가 나이 강등을 고정한다.
fn roster_verdict_at(index: &RosterIndex, code: &str, today: NaiveDate) -> NxtRosterVerdict {
    let Ok(covers) = NaiveDate::parse_from_str(&index.covers_to, "%Y%m%d") else {
        return NxtRosterVerdict::NoRoster;
    };
    let age_days = (today - covers).num_days();
    if age_days > NXT_ROSTER_MAX_AGE_DAYS {
        return NxtRosterVerdict::NoRoster;
    }
    if index.codes.contains(code.trim()) {
        NxtRosterVerdict::Listed
    } else {
        NxtRosterVerdict::NotListed {
            covers_to: index.covers_to.clone(),
            age_days,
        }
    }
}

/// `code` 가 NXT 로스터에 있는가 — [`NxtRosterVerdict`] 참조.
/// 파일 부재/파싱 실패/노후는 전부 `NoRoster`(게이트 오프)로 접힌다.
pub fn nxt_roster_verdict(data_root: &str, code: &str) -> NxtRosterVerdict {
    let path = nxt_roster_path(data_root);
    let Some(idx) = load_roster_index(&path) else {
        return NxtRosterVerdict::NoRoster;
    };
    let today = crate::util::today_kst_date();
    let verdict = roster_verdict_at(&idx, code, today);
    if verdict == NxtRosterVerdict::NoRoster {
        // 파일은 있는데 낡아서 강등됐다 — 하루 1회만 알린다(아카이버 점검 신호).
        let mut warned = NXT_ROSTER_STALE_WARNED.lock().unwrap();
        if *warned != Some(today) {
            *warned = Some(today);
            tracing::warn!(
                "nxt roster {} 가 낡아(covers_to={}, {}일 초과) 게이트를 끈다 — \
                 scripts/nxt-archive-daily.py 파이프를 점검할 것",
                path.display(),
                idx.covers_to,
                NXT_ROSTER_MAX_AGE_DAYS
            );
        }
    }
    verdict
}

/// Read stored candles for a watch-bot timeframe (daily/weekly/monthly/yearly) on a
/// venue. Empty when the timeframe is not persisted or nothing is stored yet.
pub fn read_for_timeframe(
    data_root: &str,
    venue: &str,
    code: &str,
    timeframe: &str,
) -> Vec<Candle> {
    crate::store_timeframe::read_for_timeframe(
        timeframe, |_| true, crate::minute_backing::MinuteLabel::End,
        |period| read_candles(data_root, venue, period, code),
    )
}

/// [`read_for_timeframe`] 의 **꼬리 한정** 판 — 최근 `max_rows` 봉만 읽는다.
///
/// 차트 읽기 경로처럼 "최근 N봉"만 쓰는 소비자를 위한 것이다. 꼬리 읽기가 성립하지
/// 않는 파일은 자동으로 전체 읽기로 폴백하므로 결과는 `read_for_timeframe` 의
/// 마지막 `max_rows` 봉과 같다(경계에서 접히는 중복 일봉 1행 차이는 있을 수 있어
/// 호출부가 여유분을 얹어 부른다).
pub fn read_for_timeframe_tail(
    data_root: &str,
    venue: &str,
    code: &str,
    timeframe: &str,
    max_rows: usize,
) -> Vec<Candle> {
    let tail = |period: &str, rows: usize| -> Vec<Candle> {
        read_candles_tail(data_root, venue, period, code, rows)
            .unwrap_or_else(|| read_candles(data_root, venue, period, code))
    };
    if let Some(ncnt) = minute_ncnt(timeframe) {
        let direct = tail(&format!("{ncnt}m"), max_rows);
        if !direct.is_empty() || ncnt == 1 {
            return direct;
        }
        // 1m 기반 집계: N분봉 max_rows 개를 채우려면 1m 이 그 N배 필요하고,
        // 버킷 경계가 걸치므로 한 버킷분을 더 읽는다.
        let base_rows = max_rows
            .saturating_mul(ncnt as usize)
            .saturating_add(ncnt as usize);
        let base_1m = tail("1m", base_rows);
        if base_1m.is_empty() {
            return direct;
        }
        // 창을 잘랐다면 **가장 오래된 버킷은 부분봉**이다(그 버킷의 앞쪽 1분봉이
        // 창 밖에 남았다). 전체 읽기와 값이 달라지므로 버린다 — 나머지 버킷은
        // 자기 1분봉을 모두 창 안에 갖고 있어 전체 읽기와 동일하다.
        let truncated = base_1m.len() >= base_rows;
        let mut agg = aggregate_stored_minutes(&base_1m, ncnt);
        if truncated && !agg.is_empty() {
            agg.remove(0);
        }
        if agg.len() > max_rows {
            agg.drain(0..agg.len() - max_rows);
        }
        return agg;
    }
    match period_for_timeframe(timeframe) {
        Some(period) => tail(period, max_rows),
        None => vec![],
    }
}

/// 그 축의 오늘 세션이 지금 **봉이 변할 수 있는 구간**인가 —
/// `[첫 체결 가능 시각, 정산 시각)` 안이고 오늘이 주말이 아닐 때만 참.
///
/// 세션 시간표는 `session.rs`(단일 진실원)에서 가져오고, 정산 시각은 스토어
/// 갱신기와 같은 `venue_settle_hhmm` 을 쓴다 — 두 값이 갈리면 "스토어에도 없고
/// LS 도 안 부르는" 구멍이 생긴다.
pub fn venue_live_window_open(venue: &str, now_kst: chrono::NaiveDateTime) -> bool {
    if crate::domestic_session::is_weekend_kst(now_kst.date()) {
        return false;
    }
    let mins = now_kst.time().hour() as i32 * 60 + now_kst.time().minute() as i32;
    let open = crate::domestic_session::venue_first_trade_minute(normalize_venue(venue));
    let (sh, sm) = venue_settle_hhmm(venue);
    mins >= open && mins < (sh as i32 * 60 + sm as i32)
}

/// 지금부터 그 축의 **다음 개장(첫 체결 가능) 시각**까지 남은 시간.
/// 닫힌 구간의 캐시 TTL 상한으로 쓴다 — 닫혀 있는 동안에는 오늘 버킷 값이 변할 수 없다.
pub fn until_next_venue_open(venue: &str, now_kst: chrono::NaiveDateTime) -> std::time::Duration {
    let open_min = crate::domestic_session::venue_first_trade_minute(normalize_venue(venue));
    let (oh, om) = ((open_min / 60) as u32, (open_min % 60) as u32);
    let mut day = now_kst.date();
    for _ in 0..8 {
        if !crate::domestic_session::is_weekend_kst(day) {
            if let Some(open_at) = day.and_hms_opt(oh, om, 0) {
                if open_at > now_kst {
                    let secs = (open_at - now_kst).num_seconds().max(0) as u64;
                    return std::time::Duration::from_secs(secs);
                }
            }
        }
        day = day.succ_opt().unwrap_or(day);
    }
    std::time::Duration::from_secs(3600)
}

/// **오늘(미확정) 일봉 계열 봉을 LS 에서 받아야 하는가.**
///
/// 사용자 확정 설계는 "오늘 진행 중인 봉만 LS, 나머지는 로컬 스토어"다. 그 설계가
/// 성립하려면 **오늘 봉이 존재할 수 없거나 이미 스토어에 확정으로 들어 있는 구간에는
/// LS 콜이 0** 이어야 한다. 실측(2026-08-17 00:17 KST, 장전): 이 가드가 없어서
/// unified 일봉 첫 로드가 2.25~2.27초(전액 LS 페이스 게이트 sleep)였고, 돌아온
/// 오늘 봉은 0개였다.
///
/// 판정 순서:
/// 1. 스토어의 마지막 봉이 **오늘 버킷**에 있고 그 봉이 이미 확정이면 → 필요 없음.
///    (예: 21:00 KST 의 krx 일봉 — 20:10 갱신기가 오늘 확정봉을 이미 넣었다.
///    주말에 보는 금요일 주봉도 여기서 걸린다.)
/// 2. `D` 버킷은 **오늘 하루** 자체다. 오늘이 주말이거나 아직 그 축의 첫 체결 시각
///    전이면 오늘 봉이 존재할 수 없다 → 필요 없음.
///    W/M/Y 는 진행 중인 버킷이 지난 거래일들을 담고 있어 주말·장전에도 값이 있으므로
///    이 규칙을 적용하지 않는다(스토어는 W 를 금요일, M 을 월말에만 적재한다).
/// 3. 그 밖 → 필요함.
///
/// 공휴일은 판정하지 않는다(엔진에 국장 휴장 달력이 없다). 공휴일의 헛콜은
/// 호출부의 오늘-봉 캐시가 흡수한다 — 없는 달력을 지어내 실제 거래일의 오늘 봉을
/// 잃는 쪽이 훨씬 나쁘다.
pub fn daily_live_leg_needed(
    store_last_ts: Option<i64>,
    period: &str,
    venue: &str,
    now_kst: chrono::NaiveDateTime,
) -> bool {
    let p = period_for_timeframe(period).unwrap_or("D");
    if let Some(ts) = store_last_ts {
        if let Some(bar_date) = chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.date_naive()) {
            let same_bucket = bucket_final_trading_day(bar_date, p)
                == bucket_final_trading_day(now_kst.date(), p);
            if same_bucket && !is_unsettled_daily_bar(ts, p, venue, now_kst) {
                return false;
            }
        }
    }
    if p == "D" {
        let mins = now_kst.time().hour() as i32 * 60 + now_kst.time().minute() as i32;
        if crate::domestic_session::is_weekend_kst(now_kst.date())
            || mins < crate::domestic_session::venue_first_trade_minute(normalize_venue(venue))
        {
            return false;
        }
    }
    true
}

/// **오늘 분봉을 LS(t8452)에서 받아야 하는가.** 일봉의 [`daily_live_leg_needed`] 와
/// 같은 취지이고, 분봉은 버킷이 항상 "오늘"이라 판정이 더 단순하다.
///
/// 1. 스토어 마지막 봉의 KST 날짜가 **오늘**이고 그 축의 정산 시각이 지났으면 →
///    스토어가 이미 오늘을 덮었다(krx 20:10 / nxt·unified 20:30 갱신기). 필요 없음.
/// 2. 오늘이 주말이거나 그 축의 첫 체결 시각 전이면 오늘 봉이 존재할 수 없다 → 필요 없음.
/// 3. 그 밖 → 필요함.
pub fn minute_live_leg_needed(
    store_last_ts: Option<i64>,
    venue: &str,
    now_kst: chrono::NaiveDateTime,
) -> bool {
    let mins = now_kst.time().hour() as i32 * 60 + now_kst.time().minute() as i32;
    let (sh, sm) = venue_settle_hhmm(venue);
    if mins >= (sh as i32 * 60 + sm as i32) {
        if let Some(ts) = store_last_ts {
            let bar_kst = chrono::DateTime::from_timestamp(ts, 0)
                .map(|dt| dt.with_timezone(&crate::util::kst_offset()).date_naive());
            if bar_kst == Some(now_kst.date()) {
                return false;
            }
        }
    }
    if crate::domestic_session::is_weekend_kst(now_kst.date())
        || mins < crate::domestic_session::venue_first_trade_minute(normalize_venue(venue))
    {
        return false;
    }
    true
}

/// Incremental refresh of one (venue, symbol, period): one bounded LS recent-window
/// fetch merged into the store. Fast vs a full backfill, so it can run every day.
/// Recent-window start (YYYYMMDD) for the daily incremental update, sized so the
/// in-progress bar for each period is always re-fetched and merged.
fn update_window_start_at(period: &str, now: chrono::DateTime<Utc>) -> String {
    let configured = std::env::var("CANDLE_UPDATE_WINDOW_DAYS_D").ok();
    let (days, invalid) = update_window_days(period, configured.as_deref());
    static WARNED: AtomicBool = AtomicBool::new(false);
    if invalid && !WARNED.swap(true, Ordering::SeqCst) {
        tracing::warn!("CANDLE_UPDATE_WINDOW_DAYS_D must be 1..=400; using 30");
    }
    let start =
        (now.with_timezone(&crate::util::kst_offset()) - chrono::Duration::days(days)).date_naive();
    start.format("%Y%m%d").to_string()
}

/// CAL-0c: a resumed campaign keeps its frozen target even after the normal
/// update window has moved past it. Both LS and KIS must start no later than
/// that target for every persisted period; KIS caps the resulting range below.
fn update_request_start_at(period: &str, now: chrono::DateTime<Utc>, target_date: &str) -> String {
    let start = update_window_start_at(period, now);
    match parse_target_date(target_date) {
        Some(target) if target.format("%Y%m%d").to_string() < start => {
            target.format("%Y%m%d").to_string()
        }
        _ => start,
    }
}

/// KH-1: preserve the core's entire requested range, including a frozen target.
fn kis_request_range(_period: &str, start: &str, end: &str, target_date: &str) -> (String, String) {
    let parse = |raw: &str| NaiveDate::parse_from_str(raw, "%Y%m%d").ok();
    let (Some(from), Some(to), Some(target)) =
        (parse(start), parse(end), parse_target_date(target_date))
    else {
        return (start.into(), end.into());
    };
    (
        from.min(target).format("%Y%m%d").to_string(),
        to.max(target).format("%Y%m%d").to_string(),
    )
}

fn update_window_days(period: &str, daily_raw: Option<&str>) -> (i64, bool) {
    match period.to_ascii_uppercase().as_str() {
        "W" => (400, false),
        "M" => (1200, false),
        "Y" => (4000, false),
        _ => daily_update_window_days(daily_raw),
    }
}

fn daily_update_window_days(raw: Option<&str>) -> (i64, bool) {
    match raw {
        None => (30, false),
        Some(value) => match value.trim().parse::<i64>() {
            Ok(days @ 1..=400) => (days, false),
            _ => (30, true),
        },
    }
}

/// Recent-window start (YYYYMMDD) for the minute incremental: ~7 calendar days back
/// covers weekends + a holiday gap so a just-closed session is never missed.
/// CAL-0c F02: the explicit D target (a catch-up can be older than 7 days, up
/// to the D window) widens the start so the requested range always contains it.
/// The injected clock replaces the wall clock for replayable requests.
fn minute_update_window_start_at(now: chrono::DateTime<Utc>, target_date: &str) -> String {
    let recent =
        (now.with_timezone(&crate::util::kst_offset()) - chrono::Duration::days(7)).date_naive();
    parse_target_date(target_date)
        .map_or(recent, |target| target.min(recent))
        .format("%Y%m%d")
        .to_string()
}

fn parse_target_date(raw: &str) -> Option<NaiveDate> {
    crate::util::parse_ymd_flexible(raw)
}

/// CAL-0c F02: a past target (catch-up, or a campaign resumed after midnight)
/// is a confirmed trading day, so a successful minute response must contain at
/// least one bar of that KST date; otherwise the coordinate stays incomplete.
fn minute_target_covered(bars: &[Candle], target: NaiveDate) -> bool {
    let kst = crate::util::kst_offset();
    bars.iter().any(|bar| {
        chrono::DateTime::from_timestamp(bar.ts, 0)
            .is_some_and(|at| at.with_timezone(&kst).date_naive() == target)
    })
}

/// 갱신 페치와 저장분의 **겹침 구간 종가 대조**.
///
/// `merge_write` 는 ts-upsert 라, 액면분할이 나면 소스는 전 시계열을 새
/// 배율로 소급하는데 스토어는 재페치한 창(30일)만 새 배율이 된다 — 한 파일에
/// 두 배율이 섞여 그 종목 백테스트가 통째로 오염된다(2018 분할이 백필 이전이라
/// 아직 안 터졌을 뿐). 겹침 봉의 종가가 다르면 소급 수정이 일어났다는 뜻이므로
/// 전체 재백필로 파일을 통째로 교체한다.
///
/// 오늘(KST) 봉은 장중 갱신으로 당연히 달라지므로 **확정 봉만** 비교한다.
#[cfg(test)]
fn overlap_close_mismatch(
    existing: &[Candle],
    fetched: &[Candle],
    today_start_ts: i64,
) -> Option<(i64, f64, f64)> {
    use std::collections::HashMap;
    let stored: HashMap<i64, f64> = existing
        .iter()
        .filter(|c| c.ts < today_start_ts)
        .map(|c| (c.ts, c.close))
        .collect();
    for c in fetched {
        if c.ts >= today_start_ts {
            continue;
        }
        if let Some(prev_close) = stored.get(&c.ts) {
            // 가격은 원 단위 정수다 — 0.5 넘게 다르면 반올림이 아니라 값이 바뀐 것.
            if (prev_close - c.close).abs() > 0.5 {
                return Some((c.ts, *prev_close, c.close));
            }
        }
    }
    None
}

/// 전체 재백필 응답 `full` 이 기존 스토어 `existing` 을 **대체해도 되는가.**
///
/// 2026-08-03~08 incident 의 심장이었던 가드
/// `full.len() >= existing.len().min(bars.len())` 는 30일 창 페치(`bars` ≈ 21행)의
/// `.min()` 때문에 사실상 무력이었다 — KIS 단일 페이지 100행이 7,541행짜리 이력을
/// 통과·교체했다(krx/D 166종목 절단, 08-17 ETN 4종 재발). 여기서는 응답 자체의
/// 성질로 "부분"과 "전체"를 가른다:
///
/// 1. **깊이 커버**: full 의 첫 봉이 기존 첫 봉보다 늦으면 부분 응답이다.
///    (KIS 단일 페이지는 최근 100행뿐이라 여기서 반드시 탈락한다.)
/// 2. **행수 하한**: 정당한 정리(상폐 직전 등)로 행이 다소 줄 수는 있지만, 전량
///    재페치가 기존의 절반 밑으로 떨어지면 부분 응답이다. 수정주가 재기준화는
///    행수가 같아(값만 다름) 그대로 통과한다.
///
/// 불허 = 교체 보류(기존 스토어 유지, 내일 창이 재감지). 데이터를 잃는 쪽이 배율
/// 섞임 하루보다 항상 나쁘다.
#[cfg(test)]
fn rebase_replace_allowed(existing: &[Candle], full: &[Candle]) -> bool {
    let Some(f0) = full.first() else {
        return false;
    };
    let covers = existing
        .first()
        .is_none_or(|e0| normalize_daily_ts(f0.ts) <= normalize_daily_ts(e0.ts));
    covers && full.len().saturating_mul(2) >= existing.len()
}

/// 소급 수정 재백필 **전용** 전 이력 페치. LS t8451 전체 페이저를 완주한
/// 결과만 교체 후보다. 실패/0행을 빈 성공으로 접는 방식은 재기준 충돌을
/// `complete`로 위장하므로 오류로 올린다.
#[cfg(test)]
async fn replace_write(
    data_root: &str,
    venue: &str,
    period: &str,
    code: &str,
    bars: &[Candle],
) -> Result<usize> {
    // Use the same canonical root as merge_write_from_source and reimport.
    let normalized_root = std::fs::canonicalize(data_root)?;
    let data_root = normalized_root.to_str().context("non-UTF8 root")?;
    let first = (|| -> crate::series_ledger_store::Result<_> {
        let permit = crate::series_ledger_store::runtime_write(data_root)?;
        Ok(permit)
    })();
    let permit = match first {
        Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
            runtime_write_after_contention(data_root).await?
        }
        result => result?,
    };
    let lock = crate::backfill_util::file_lock(&csv_path(data_root, venue, period, code));
    let _guard = lock.lock().await;
    let mut sorted: Vec<Candle> = bars.to_vec();
    // merge_write 와 같은 이유로 일봉 계열 ts 를 스냅한 뒤 dedup 한다.
    if minute_ncnt(period).is_none() {
        for c in &mut sorted {
            c.ts = normalize_daily_ts(c.ts);
        }
    }
    sorted.sort_by_key(|c| c.ts);
    sorted = collapse_daily_rows(sorted, period);
    let existing_rows = read_candles(data_root, venue, period, code).len();
    if sorted.len().saturating_mul(2) < existing_rows {
        anyhow::bail!(
            "replace_write refused for {venue}/{code}/{period}: {} rows would replace {} \
             (기존의 절반 미만 — 부분 응답으로 판단, 기존 스토어 유지)",
            sorted.len(),
            existing_rows
        );
    }
    write_candles_with_permit(&permit, data_root, venue, period, code, &sorted)?;
    Ok(sorted.len())
}

#[allow(unused_variables)]
async fn update_symbol_period_ls(
    state: &EngineState,
    task: &UpdateTask,
    target_date: &str,
    allow_rebase: bool,
    max_physical_attempts: Option<u8>,
) -> Result<usize> {
    anyhow::bail!("provider_retired: LS domestic candle ingestion disabled (U5/U10)")
}

fn kis_daily_number(row: &Value, field: &str) -> Result<f64> {
    match row.get(field) {
        Some(Value::String(value)) => value
            .trim()
            .parse::<f64>()
            .with_context(|| format!("KIS {field} is not numeric")),
        Some(Value::Number(value)) => value
            .as_f64()
            .ok_or_else(|| anyhow!("KIS {field} is not finite")),
        _ => Err(anyhow!("KIS {field} is missing")),
    }
}

fn parse_kis_daily_rows(payload: &Value) -> Result<Vec<Candle>> {
    let rows = payload
        .get("output2")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("KIS FHKST03010100 response missing output2 array"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let date = row
            .get("stck_bsop_date")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow!("KIS stck_bsop_date is missing"))?;
        let parsed = NaiveDate::parse_from_str(date, "%Y%m%d")
            .with_context(|| format!("KIS stck_bsop_date is invalid: {date}"))?;
        let ts = parsed
            .and_hms_opt(0, 0, 0)
            .expect("valid UTC midnight")
            .and_utc()
            .timestamp();
        out.push(Candle::new(
            ts,
            kis_daily_number(row, "stck_oprc")?,
            kis_daily_number(row, "stck_hgpr")?,
            kis_daily_number(row, "stck_lwpr")?,
            kis_daily_number(row, "stck_clpr")?,
            kis_daily_number(row, "acml_vol")?,
        ));
    }
    out.sort_by_key(|row| row.ts);
    out.dedup_by_key(|row| row.ts);
    Ok(out)
}

fn kis_market_code(venue: &str) -> &'static str {
    match normalize_venue(venue) {
        "nxt" => "NX",
        "unified" => "UN",
        _ => "J",
    }
}

/// Approved N7-C fallback only. The gateway route fixes GET + FHKST03010100 and
/// validates the exact symbol/venue/period/date tuple before reaching KIS.
async fn update_symbol_period_kis(
    state: &EngineState,
    venue: &str,
    code: &str,
    period: &str,
    target_date: &str,
    catch_up: Option<&PeriodCompletion>,
) -> Result<UpdateProviderSuccess> {
    update_symbol_period_kis_at(
        state,
        venue,
        code,
        period,
        target_date,
        Utc::now(),
        catch_up,
    )
    .await
}

// Explicit clock keeps the KIS supplement's request range replayable offline
// (CAL-0c 수리 5); admission/window checks still use the wall clock.
async fn update_symbol_period_kis_at(
    state: &EngineState,
    venue: &str,
    code: &str,
    period: &str,
    target_date: &str,
    now: chrono::DateTime<Utc>,
    catch_up: Option<&PeriodCompletion>,
) -> Result<UpdateProviderSuccess> {
    let task = UpdateTask {
        venue: venue.into(),
        code: code.into(),
        period: period.into(),
        key: completed_key(venue, code, period),
        catch_up: catch_up.cloned(),
    };
    let mut progress = UpdateProgress {
        target_date: target_date.into(),
        ..Default::default()
    };
    let id = coordinate_id(&progress, &task);
    progress
        .coordinates
        .insert(id, UpdateCoordinateState::default());
    kis_pages::collect(state, &task, target_date, now, &mut progress, true).await
}

/// 기업행위(감자·재상장 등) 점프 원장.
///
/// 인접 확정 일봉 종가가 0.5x~2.0x 를 벗어나면 정상 가격 변동일 수 없다
/// (상하한가 ±30%). 실측: 2026년에만 66건 — 전부 감자·재상장의 정상 표현이고
/// 원소스와 일치했지만, **가격만 보는 백테스트는 이 점프를 수익으로 오인**한다.
/// 원장은 ① 백테스트 경고 ② 유니버스 필터가 함께 쓰는 단일 근거다.
pub fn scan_corporate_event_jumps(candles: &[Candle]) -> Vec<(i64, f64)> {
    let mut out = Vec::new();
    let mut prev: Option<f64> = None;
    for c in candles {
        if c.close <= 0.0 {
            prev = None;
            continue;
        }
        if let Some(p) = prev {
            let ratio = c.close / p;
            if !(0.5..=2.0).contains(&ratio) {
                out.push((c.ts, ratio));
            }
        }
        prev = Some(c.close);
    }
    out
}

/// 전 종목 일봉을 스캔해 원장(`corporate-events.json`)을 새로 쓴다.
/// 일일 갱신 뒤에 돈다 — 파일 4,368개 읽기는 1초 미만이라 매일 무해하다.
pub fn rebuild_corporate_event_ledger(data_root: &str, venue: &str) -> Result<usize> {
    let symbols = load_symbols(data_root);
    let mut ledger: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    for symbol in &symbols {
        let candles = read_candles(data_root, venue, "D", &symbol.code);
        let jumps = scan_corporate_event_jumps(&candles);
        if jumps.is_empty() {
            continue;
        }
        ledger.insert(
            symbol.code.clone(),
            jumps
                .into_iter()
                .map(|(ts, ratio)| {
                    serde_json::json!({
                        "ts": ts,
                        "ratio": (ratio * 100.0).round() / 100.0,
                    })
                })
                .collect(),
        );
    }
    let n = ledger.len();
    let path = store_dir(data_root).join("corporate-events.json");
    crate::util::write_atomic_bytes(&path, serde_json::to_string(&ledger)?.as_bytes())?;
    Ok(n)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UpdateTask {
    venue: String,
    code: String,
    period: String,
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catch_up: Option<PeriodCompletion>,
}

#[derive(Clone, Debug)]
struct PlannedScopeBlock {
    scope: String,
    reason: String,
    proof_ids: Vec<String>,
}

#[derive(Default)]
struct UpdatePlan {
    tasks: Vec<UpdateTask>,
    scope_blocks: Vec<PlannedScopeBlock>,
    roster_proof_ids: BTreeMap<String, String>,
}

fn current_nxt_roster_for_update(
    data_root: &str,
    today: NaiveDate,
) -> Option<(HashSet<String>, String)> {
    let path = nxt_roster_path(data_root);
    let idx = load_roster_index(&path)?;
    if matches!(
        roster_verdict_at(&idx, "", today),
        NxtRosterVerdict::NoRoster
    ) || idx.current_codes.is_empty()
    {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some((
        idx.current_codes.clone(),
        crate::util::sha256_hex(&bytes),
    ))
}

/// 현행 NXT 로스터(최근 거래일 거래분)에 `code` 가 있는가. 로스터가 없거나 낡았으면
/// `None`(모름) — 수집 대상 추가 즉시 적재가 nxt 키를 등록할지 판정한다(PLAN-v0.3 §3.2).
pub(crate) fn nxt_roster_current_lists(data_root: &str, code: &str) -> Option<bool> {
    current_nxt_roster_for_update(data_root, crate::util::today_kst_date())
        .map(|(codes, _)| codes.contains(code.trim()))
}

/// Build a stable update order. Sorting keeps `next_key` restart-safe. A missing
/// NXT roster becomes an explicit NXT-only scope block; it never erases KRX work.
fn update_tasks_at(
    data_root: &str,
    symbols: &[Symbol],
    venues: &[String],
    periods: &[String],
    today: NaiveDate,
) -> UpdatePlan {
    let mut plan = UpdatePlan::default();
    let wants_nxt = venues.iter().any(|venue| normalize_venue(venue) == "nxt");
    let nxt_current = wants_nxt
        .then(|| current_nxt_roster_for_update(data_root, today))
        .flatten();
    if wants_nxt && nxt_current.is_none() {
        let path = nxt_roster_path(data_root);
        let proof_ids = std::fs::read(&path)
            .ok()
            .map(|bytes| vec![crate::util::sha256_hex(&bytes)])
            .unwrap_or_default();
        plan.scope_blocks.push(PlannedScopeBlock {
            scope: "venue:nxt".to_string(),
            reason: "roster_unavailable".to_string(),
            proof_ids,
        });
    }
    if let Some((_, proof_id)) = &nxt_current {
        plan.roster_proof_ids
            .insert("nxt".to_string(), proof_id.clone());
    }
    for venue in venues {
        let normalized = normalize_venue(venue);
        if normalized == "nxt" && nxt_current.is_none() {
            continue;
        }
        for symbol in symbols {
            if is_ingestion_excluded(&symbol.code) {
                continue;
            }
            if normalized == "nxt"
                && !nxt_current
                    .as_ref()
                    .is_some_and(|(codes, _)| codes.contains(&symbol.code))
            {
                continue;
            }
            for period in periods {
                plan.tasks.push(UpdateTask {
                    venue: normalized.to_string(),
                    code: symbol.code.clone(),
                    period: period.clone(),
                    key: completed_key(venue, &symbol.code, period),
                    catch_up: None,
                });
            }
        }
    }
    plan.tasks.sort_by(|a, b| a.key.cmp(&b.key));
    plan.tasks.dedup_by(|a, b| a.key == b.key);
    plan
}

#[cfg(test)]
fn update_tasks(
    data_root: &str,
    symbols: &[Symbol],
    venues: &[String],
    periods: &[String],
) -> Vec<UpdateTask> {
    update_tasks_at(
        data_root,
        symbols,
        venues,
        periods,
        crate::util::today_kst_date(),
    )
    .tasks
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdateProvider {
    Ls,
    Kis,
}

impl UpdateProvider {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ls => "ls",
            Self::Kis => "kis",
        }
    }
}

#[derive(Clone, Debug)]
enum UpdateProviderSuccess {
    ProviderGap {rows:usize,proof_ids:Vec<String>,unhandled:usize,excluded:usize},
    Complete {
        rows: usize,
        proof_ids: Vec<String>,
    },
    // Legacy executor/fixture outcome retained for HALT compatibility. KH-1
    // cannot construct it from a short or empty provider page.
    #[cfg_attr(not(test), allow(dead_code))]
    NoTradeProved {
        proof_ids: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdateErrorKind {
    StorageUnavailable,
    GenerationBusy,
    Transient,
    Deterministic,
    Global,
    RecoveryConflict,
}

#[derive(Clone, Debug)]
pub(crate) struct UpdateAttemptError {
    pub(crate) kind: UpdateErrorKind,
    pub(crate) error_class: String,
    pub(crate) message: String,
    pub(crate) retry_after_secs: Option<u64>,
    pub(crate) proof_ids: Vec<String>,
    pub(crate) basis_change: Option<crate::basis_change::BasisChangeDetail>,
}

fn retry_after_seconds(message: &str) -> Option<u64> {
    message
        .split_whitespace()
        .find_map(|part| part.strip_prefix("retry_after_seconds="))
        .and_then(|value| value.parse::<u64>().ok())
}

pub(crate) fn classify_attempt_error(
    provider: UpdateProvider,
    error: anyhow::Error,
) -> UpdateAttemptError {
    let message: String = format!("{error:#}").chars().take(512).collect();
    if error.is::<collection_gate::ShuttingDown>() {
        return UpdateAttemptError {
            kind: UpdateErrorKind::Transient,
            error_class: "core_engine_shutting_down".into(),
            message,
            retry_after_secs: None,
            proof_ids: vec![],
            basis_change: None,
        };
    }
    if error.is::<MinuteCollectionUnavailable>() {
        return UpdateAttemptError {
            kind: UpdateErrorKind::Transient,
            error_class: "minute_collection_not_admitted".into(),
            message,
            retry_after_secs: None,
            proof_ids: vec![],
            basis_change: None,
        };
    }
    if let Some(_store_error) = error.downcast_ref::<crate::series_ledger_store::StoreError>() {
        if common_engine::is_generation_busy_error(&error) {
            return UpdateAttemptError {
                kind: UpdateErrorKind::GenerationBusy,
                error_class: "generation_busy".into(),
                message,
                retry_after_secs: None,
                proof_ids: vec![],
                basis_change: None,
            };
        }
        return UpdateAttemptError {
            kind: UpdateErrorKind::StorageUnavailable,
            error_class: "storage_pending".into(),
            message,
            retry_after_secs: None,
            proof_ids: vec![],
            basis_change: None,
        };
    }
    if let Some(credential) = error.downcast_ref::<crate::ls_coordinator::CredentialUnavailable>() {
        return UpdateAttemptError {
            kind: if credential.all_eligible_unavailable {
                UpdateErrorKind::Global
            } else {
                UpdateErrorKind::Transient
            },
            error_class: if credential.all_eligible_unavailable {
                "provider_global"
            } else {
                "credential_unavailable"
            }
            .into(),
            message,
            retry_after_secs: Some(30),
            proof_ids: vec![],
            basis_change: None,
        };
    }
    let lower = message.to_ascii_lowercase();
    let (kind, error_class) = if lower.contains("recovery_conflict") {
        (UpdateErrorKind::RecoveryConflict, "recovery_conflict")
    } else if lower.contains("label_unverified") {
        (UpdateErrorKind::Deterministic, "label_unverified")
    } else if lower.contains("basis_mismatch") {
        (UpdateErrorKind::Deterministic, "basis_mismatch")
    } else if lower.contains("credentials absent")
        || lower.contains("principal is unavailable")
        || lower.contains("ingestion client unavailable")
        || lower.contains("central egress")
        || lower.contains("caller secret")
        || lower.contains("config not loaded")
        || lower.contains("environment not loaded")
        || lower.contains("missing kis")
        || lower.contains("missing ls")
        || lower.contains("invalid token")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
        || lower.contains("status=401")
        || lower.contains("status=403")
        || lower.contains("http 401")
        || lower.contains("http 403")
        || lower.contains("no space left")
        || lower.contains("permission denied")
    {
        (UpdateErrorKind::Global, "provider_global")
    } else if provider == UpdateProvider::Kis
        && (lower.contains("rt_cd=")
            || lower.contains("kis api error")
            || lower.contains("response is not json")
            || lower.contains("missing output2")
            || lower.contains("parse kis fallback"))
        && !lower.contains("igw00201")
        && !lower.contains("rate-limit")
        && !lower.contains("rate limit")
    {
        // The private gateway maps KIS business/schema failures to 5xx so the
        // route itself remains fail-closed. They are still coordinate-local,
        // deterministic fallback failures unless the preserved provider message
        // proves throttle/auth; treating the outer 5xx alone as an outage would
        // let one bad symbol open the universe-wide breaker.
        (UpdateErrorKind::Deterministic, "provider_response_invalid")
    } else if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("transport")
        || lower.contains("rate-limit")
        || lower.contains("rate_limited")
        || lower.contains("status=429")
        || lower.contains("status=500")
        || lower.contains("status=502")
        || lower.contains("status=503")
        || lower.contains("status=504")
        || lower.contains("igw00201")
    {
        (UpdateErrorKind::Transient, "provider_transient")
    } else if lower.contains("nonpositiveprice") || lower.contains("nonpositive price") {
        (UpdateErrorKind::Deterministic, "nonpositive_price")
    } else if lower.contains("ls_no_data_without_proof") {
        (UpdateErrorKind::Deterministic, "provider_empty")
    } else if lower.contains("integrity rejected") {
        (UpdateErrorKind::Deterministic, "integrity_rejected")
    } else {
        (UpdateErrorKind::Deterministic, "provider_response_invalid")
    };
    let basis_change = if error_class == "basis_mismatch" {
        error
            .chain()
            .find_map(|cause| cause.downcast_ref::<crate::basis_change::BasisMismatch>())
            .map(|basis| basis.detail().clone())
            .or_else(|| {
                Some(crate::basis_change::BasisChangeDetail {
                    reference_bucket: None,
                    ratio: None,
                    issue_kind: Some(crate::basis_change::basis_issue_kind(&message).to_string()),
                })
            })
    } else {
        None
    };
    let proof_material = format!("{}\n{}\n{}", provider.as_str(), error_class, message);
    UpdateAttemptError {
        kind,
        error_class: error_class.to_string(),
        retry_after_secs: retry_after_seconds(&message),
        proof_ids: vec![crate::util::sha256_hex(proof_material.as_bytes())],
        message,
        basis_change,
    }
}

trait UpdateExecutor: Send {
    fn fork(&self) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
    fn collection_state(&self) -> Option<&EngineState> {
        None
    }
    #[cfg(test)]
    fn fixture_keys(&self) -> usize {
        1
    }

    fn prepare_halt<'a>(
        &'a mut self,
        _date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
        Box::pin(async { None })
    }
    fn halt_status<'a>(
        &'a mut self,
        _symbol: &'a str,
        _date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<halt::Check>> + Send + 'a>> {
        Box::pin(async { anyhow::bail!("halt status unavailable") })
    }

    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        _progress: &'a mut UpdateProgress,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        self.execute(task, UpdateProvider::Kis, target)
    }

    fn set_physical_cap(&mut self, _cap: Option<u8>) {}

    fn coordinate_write(
        &mut self,
        data_root: &str,
        _task: &UpdateTask,
    ) -> crate::series_ledger_store::Result<crate::series_ledger_store::RuntimeWritePermit> {
        crate::series_ledger_store::runtime_write(data_root)
    }

    fn contention_retry_delay(&self, attempt: usize) -> std::time::Duration {
        std::time::Duration::from_millis(GENERATION_BUSY_RETRY_MS[attempt])
    }

    /// CAL-0c 수리 2: storage evidence for a D/minute target (see
    /// [`stored_target_row`]). Executors that do not write the store override it.
    fn target_row_stored(&self, data_root: &str, task: &UpdateTask, target: &str) -> bool {
        stored_target_row(data_root, task, target)
    }

    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        provider: UpdateProvider,
        target_date: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    >;
}

#[derive(Clone)]
struct ProductionUpdateExecutor<'a> {
    state: &'a EngineState,
    allow_rebase: bool,
    max_physical_attempts: Option<u8>,
}

impl UpdateExecutor for ProductionUpdateExecutor<'_> {
    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        progress: &'a mut UpdateProgress,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            kis_pages::collect(self.state, task, target, Utc::now(), progress, true)
                .await
                .map_err(|e| classify_attempt_error(UpdateProvider::Kis, e))
        })
    }

    fn prepare_halt<'a>(
        &'a mut self,
        date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
        Box::pin(async move { Some(halt::prepare(self.state, date).await) })
    }
    fn halt_status<'a>(
        &'a mut self,
        symbol: &'a str,
        date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<halt::Check>> + Send + 'a>> {
        Box::pin(halt::query_kis(self.state, symbol, date))
    }

    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn collection_state(&self) -> Option<&EngineState> {
        Some(self.state)
    }

    fn set_physical_cap(&mut self, cap: Option<u8>) {
        self.max_physical_attempts = cap;
    }

    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        provider: UpdateProvider,
        target_date: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            match provider {
                UpdateProvider::Ls => async {
                    let rows = update_symbol_period_ls(
                        self.state,
                        task,
                        target_date,
                        self.allow_rebase,
                        self.max_physical_attempts,
                    )
                    .await?;
                    let stored = crate::candle_csv::read_async(csv_path(
                        &self.state.data_root,
                        &task.venue,
                        &task.period,
                        &task.code,
                    ))
                    .await?;
                    Ok(UpdateProviderSuccess::Complete {
                        rows,
                        proof_ids: stored
                            .iter()
                            .filter(|r| {
                                !r.proof_id.is_empty()
                                    && parallel_update::row_in_target(r, task, target_date)
                            })
                            .map(|r| r.proof_id.clone())
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .collect(),
                    })
                }
                .await,
                UpdateProvider::Kis => {
                    update_symbol_period_kis(
                        self.state,
                        &task.venue,
                        &task.code,
                        &task.period,
                        target_date,
                        task.catch_up.as_ref(),
                    )
                    .await
                }
            }
            .map_err(|error| {
                if !self.allow_rebase && error.to_string().contains("requires_rebase") {
                    UpdateAttemptError {
                        kind: UpdateErrorKind::RecoveryConflict,
                        error_class: "requires_rebase".into(),
                        retry_after_secs: None,
                        proof_ids: vec![crate::util::sha256_hex(
                            b"manual_retry_requires_rebase",
                        )],
                        message: "requires_rebase".into(),
                        basis_change: None,
                    }
                } else {
                    classify_attempt_error(provider, error)
                }
            })
        })
    }
}

#[derive(Default)]
pub(crate) struct LegTiming {
    calls: AtomicU64,
    kis_wait_ms: AtomicU64,
    raw_save_ms: AtomicU64,
    merge_wal_ms: AtomicU64,
    coordinate_write_ms: AtomicU64,
    lock_slot_wait_ms: AtomicU64,
}
impl LegTiming {
    fn add_ms(field: &AtomicU64, elapsed: std::time::Duration) {
        field.fetch_add(elapsed.as_millis() as u64, Ordering::Relaxed);
    }
    pub(crate) fn add_kis_wait(&self, elapsed: std::time::Duration) {
        Self::add_ms(&self.kis_wait_ms, elapsed);
    }
    pub(crate) fn add_raw_save(&self, elapsed: std::time::Duration) {
        Self::add_ms(&self.raw_save_ms, elapsed);
    }
    pub(crate) fn add_merge_wal(&self, elapsed: std::time::Duration) {
        Self::add_ms(&self.merge_wal_ms, elapsed);
    }
    pub(crate) fn add_coordinate_write(&self, elapsed: std::time::Duration) {
        Self::add_ms(&self.coordinate_write_ms, elapsed);
    }
    pub(crate) fn add_lock_slot_wait(&self, elapsed: std::time::Duration) {
        Self::add_ms(&self.lock_slot_wait_ms, elapsed);
    }
    pub(crate) fn inc_calls(&self) {
        self.calls.fetch_add(1, Ordering::Relaxed);
    }
    #[cfg(test)]
    pub(crate) fn lock_slot_wait_ms(&self) -> u64 {
        self.lock_slot_wait_ms.load(Ordering::Relaxed)
    }
}
tokio::task_local! { pub(crate) static LEG_TIMING: Arc<LegTiming>; }
pub(crate) fn leg_timing(f: impl FnOnce(&LegTiming)) {
    let _ = LEG_TIMING.try_with(|timing| f(timing));
}
pub(crate) fn emit_leg_timing(task: &UpdateTask, timing: &LegTiming, require_target: bool) {
    let mode = if require_target { "update" } else { "backfill" };
    tracing::info!(
        event = "kr_update_leg_timing",
        mode,
        coordinate = %task.key,
        venue = %task.venue,
        symbol = %task.code,
        period = %task.period,
        calls = timing.calls.load(Ordering::Relaxed),
        kis_wait_ms = timing.kis_wait_ms.load(Ordering::Relaxed),
        raw_save_ms = timing.raw_save_ms.load(Ordering::Relaxed),
        merge_wal_ms = timing.merge_wal_ms.load(Ordering::Relaxed),
        coordinate_write_ms = timing.coordinate_write_ms.load(Ordering::Relaxed),
        lock_slot_wait_ms = timing.lock_slot_wait_ms.load(Ordering::Relaxed),
        "kr_update_leg_timing"
    );
}

#[derive(Clone, Copy)]
struct UpdateTiming {
    transient_retry: [std::time::Duration; 2],
    deterministic_retry: std::time::Duration,
    throttle: std::time::Duration,
    window: Option<std::time::Duration>,
    manual: bool,
}

impl UpdateTiming {
    fn production(venues: &[String], throttle_ms: u64) -> Self {
        let window_minutes = venues
            .iter()
            .map(|venue| {
                let normalized = normalize_venue(venue);
                let key = format!("CANDLE_UPDATE_WINDOW_MINUTES_{}", normalized.to_uppercase());
                std::env::var(key)
                    .ok()
                    .and_then(|value| value.trim().parse::<u64>().ok())
                    .unwrap_or(if normalized == "nxt" { 450 } else { 660 })
            })
            .min()
            .unwrap_or(660);
        Self {
            transient_retry: [
                std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(300),
            ],
            deterministic_retry: std::time::Duration::from_secs(60),
            throttle: std::time::Duration::from_millis(throttle_ms),
            window: Some(std::time::Duration::from_secs(
                window_minutes.saturating_mul(60),
            )),
            manual: false,
        }
    }
}

fn update_bucket_id(target_date: &str, period: &str) -> String {
    let Ok(date) = NaiveDate::parse_from_str(target_date, "%Y-%m-%d") else {
        return target_date.to_string();
    };
    match period {
        "W" => {
            let iso = date.iso_week();
            format!("{}-W{:02}", iso.year(), iso.week())
        }
        "M" => date.format("%Y-%m").to_string(),
        "Y" => date.format("%Y").to_string(),
        _ => date.format("%Y-%m-%d").to_string(),
    }
}

/// CAL-0c: D/minute coordinates are bucketed at the venue's D target; W/M/Y
/// and legacy checkpoints (no `daily_targets`) keep the campaign target.
fn task_target_date<'a>(progress: &'a UpdateProgress, task: &'a UpdateTask) -> &'a str {
    if let Some(plan) = &task.catch_up {
        return &plan.end;
    }
    if is_daily_family(&task.period) {
        if let Some(target) = progress
            .daily_targets
            .get(&task.venue)
            .filter(|target| !target.date.is_empty())
        {
            return &target.date;
        }
    }
    &progress.target_date
}

fn task_bucket_id(progress: &UpdateProgress, task: &UpdateTask) -> String {
    update_bucket_id(task_target_date(progress, task), &task.period)
}

fn coordinate_id(progress: &UpdateProgress, task: &UpdateTask) -> String {
    format!(
        "{}:equity:kr:{}:{}:{}:{}",
        progress.campaign_id,
        task.venue,
        task.code,
        task.period,
        task_bucket_id(progress, task)
    )
}

fn merge_proof_ids(target: &mut Vec<String>, incoming: &[String]) {
    for proof_id in incoming {
        if !proof_id.is_empty() && !target.contains(proof_id) {
            target.push(proof_id.clone());
        }
    }
}

fn alert_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 3,
        "error" => 2,
        "warning" => 1,
        _ => 0,
    }
}

fn record_alert(
    progress: &mut UpdateProgress,
    coordinate: &str,
    bucket_id: &str,
    error_class: &str,
    severity: &str,
    next_retry_at: Option<String>,
    proof_ids: &[String],
    now: &str,
) {
    let key = format!("{coordinate}:{bucket_id}:{error_class}");
    let alert = progress
        .alerts
        .entry(key.clone())
        .or_insert_with(|| UpdateAlert {
            key,
            severity: severity.to_string(),
            coordinate: coordinate.to_string(),
            bucket_id: bucket_id.to_string(),
            error_class: error_class.to_string(),
            first_seen: now.to_string(),
            last_seen: now.to_string(),
            count: 0,
            next_retry_at: None,
            proof_ids: Vec::new(),
        });
    alert.last_seen = now.to_string();
    alert.count = alert.count.saturating_add(1);
    if alert_rank(severity) > alert_rank(&alert.severity) {
        alert.severity = severity.to_string();
    }
    alert.next_retry_at = next_retry_at;
    merge_proof_ids(&mut alert.proof_ids, proof_ids);
}

fn apply_scope_block(
    progress: &mut UpdateProgress,
    block: PlannedScopeBlock,
    severity: &str,
    now: &str,
) {
    let scope = block.scope.clone();
    progress.scope_blocks.insert(
        scope.clone(),
        UpdateScopeBlock {
            scope: scope.clone(),
            reason: block.reason.clone(),
            first_seen_at: now.to_string(),
            last_seen_at: now.to_string(),
            proof_ids: block.proof_ids.clone(),
        },
    );
    let bucket_id = progress.target_date.clone();
    record_alert(
        progress,
        &scope,
        &bucket_id,
        &block.reason,
        severity,
        None,
        &block.proof_ids,
        now,
    );
}

struct UpdateFailureObservation<'a> {
    root: &'a str,
    provider: UpdateProvider,
    attempt: u32,
    error: &'a UpdateAttemptError,
    execution_state: UpdateExecutionState,
    next_retry_at: Option<String>,
    now: &'a str,
}

fn materialize_failure(
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    observation: UpdateFailureObservation<'_>,
) -> String {
    let UpdateFailureObservation {
        root,
        provider,
        attempt,
        error,
        execution_state,
        next_retry_at,
        now,
    } = observation;
    let id = coordinate_id(progress, task);
    let bucket_id = task_bucket_id(progress, task);
    let previous_coverage = progress.coordinates.get(&id).map(|c| c.coverage_state);
    let first_isolation = progress
        .coordinates
        .get(&id)
        .is_none_or(|c| !c.was_isolated);
    let marker_key = basis_marker_key(&task.venue, &task.code, &task.period);
    let marker_basis = progress.basis_markers.remove(&marker_key)
        .and_then(|marker| marker.basis_change);
    let state = progress
        .coordinates
        .entry(id.clone())
        .or_insert_with(|| UpdateCoordinateState {
            campaign_id: progress.campaign_id.clone(),
            asset: "equity".to_string(),
            market: "kr".to_string(),
            venue: task.venue.clone(),
            symbol: task.code.clone(),
            timeframe: task.period.clone(),
            bucket_id: bucket_id.clone(),
            execution_state: UpdateExecutionState::Queued,
            coverage_state: UpdateCoverageState::MissingRetryable,
            first_seen_at: now.to_string(),
            ..UpdateCoordinateState::default()
        });
    if state.basis_change.is_none() {
        state.basis_change = marker_basis;
    }
    state.execution_state = execution_state;
    state.coverage_state = if error.kind == UpdateErrorKind::RecoveryConflict {
        UpdateCoverageState::RecoveryConflict
    } else if matches!(
        error.error_class.as_str(),
        "nonpositive_price" | "integrity_rejected"
    ) {
        UpdateCoverageState::Quarantined
    } else {
        UpdateCoverageState::MissingRetryable
    };
    match provider {
        UpdateProvider::Ls => state.ls_attempts = attempt,
        UpdateProvider::Kis => state.kis_attempts = attempt,
    }
    state.source = provider.as_str().to_string();
    state.last_seen_at = now.to_string();
    state.next_retry_at = next_retry_at.clone();
    crate::basis_change::record_attempt(
        state,
        &error.error_class,
        error.basis_change.as_ref(),
        now,
    );
    state.last_error_class = error.error_class.clone();
    state.last_error = error.message.clone();
    state.resolved_at = None;
    state.was_isolated = true;
    merge_proof_ids(&mut state.proof_ids, &error.proof_ids);
    if state.timeframe == "D" && error.error_class == "basis_mismatch" {
        let snapshot = state.clone();
        if let Err(join_error) =
            crate::candle_store::basis_reimport::enqueue_from_state(root, &snapshot, None)
        {
            tracing::warn!(
                error = %join_error.to_string().chars().take(160).collect::<String>(),
                "basis automatic reimport enqueue failed; safety net will retry"
            );
        }
    }

    let next_coverage = state.coverage_state;
    if let Some(previous) = previous_coverage {
        transition_coverage(progress, previous, next_coverage);
    } else {
        *progress
            .coverage_counts
            .entry(next_coverage.as_str().into())
            .or_default() += 1;
    }
    let failure = progress.failures.entry(task.key.clone()).or_default();
    failure.attempts = failure.attempts.saturating_add(1);
    failure.last_error = error.message.clone();
    failure.last_failed_at = now.to_string();
    failure.resolved_at = None;
    if first_isolation {
        progress.errors = progress.errors.saturating_add(1);
    }
    record_alert(
        progress,
        &id,
        &bucket_id,
        &error.error_class,
        "warning",
        next_retry_at,
        &error.proof_ids,
        now,
    );
    id
}

/// Move one coordinate's coverage from `from` to `to`, keeping `coverage_counts`
/// consistent (the observability invariant unresolved = total - complete +
/// blocked depends on it).
fn transition_coverage(
    progress: &mut UpdateProgress,
    from: UpdateCoverageState,
    to: UpdateCoverageState,
) {
    if from == to {
        return;
    }
    if let Some(count) = progress.coverage_counts.get_mut(from.as_str()) {
        *count = count.saturating_sub(1);
    }
    *progress
        .coverage_counts
        .entry(to.as_str().to_string())
        .or_default() += 1;
}

/// CAL-0c 수리 3·4: a "successful" LS/KIS D/minute response of a CAL-0c
/// campaign counts only if the store holds the target row. Otherwise it is
/// returned as the deterministic `provider_empty` failure (the closed N7
/// vocabulary; `target_date_missing` stays in the private message), so the
/// existing LS retry -> isolation -> KIS supplement flow and its attempt budget
/// apply unchanged; minute keeps the "KIS unsupported" contract. Rows already
/// merged stay merged. Legacy campaigns (no `daily_targets`) are untouched.
fn require_stored_target<E: UpdateExecutor>(
    data_root: &str,
    progress: &UpdateProgress,
    task: &UpdateTask,
    executor: &E,
    provider: UpdateProvider,
    outcome: std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
) -> std::result::Result<UpdateProviderSuccess, UpdateAttemptError> {
    if matches!(outcome,Ok(UpdateProviderSuccess::ProviderGap{..})) {return outcome;}
    if task.catch_up.is_none()
        && (!matches!(outcome, Ok(UpdateProviderSuccess::Complete { .. }))
            || !is_daily_family(&task.period)
            || !progress.daily_targets.contains_key(&task.venue))
    {
        return outcome;
    }
    let success = outcome?;
    let target = task_target_date(progress, task);
    if executor.target_row_stored(data_root, task, target) {
        return Ok(success);
    }
    let message = format!(
        "ls_no_data_without_proof: {} response succeeded but the store has no {target} row for {} (target_date_missing)",
        provider.as_str(),
        task.key
    );
    Err(UpdateAttemptError {
        kind: UpdateErrorKind::Deterministic,
        error_class: "provider_empty".into(),
        proof_ids: vec![crate::util::sha256_hex(message.as_bytes())],
        retry_after_secs: None,
        message,
        basis_change: None,
    })
}

fn settle_target_removed(progress: &mut UpdateProgress, task: &UpdateTask, proof: String) {
    let id = coordinate_id(progress, task);
    if !progress.coordinates.contains_key(&id) {
        *progress
            .coverage_counts
            .entry(UpdateCoverageState::default().as_str().into())
            .or_default() += 1;
        let bucket_id = task_bucket_id(progress, task);
        progress.coordinates.insert(
            id.clone(),
            UpdateCoordinateState {
                campaign_id: progress.campaign_id.clone(),
                asset: "equity".into(),
                market: "kr".into(),
                venue: task.venue.clone(),
                symbol: task.code.clone(),
                timeframe: task.period.clone(),
                bucket_id,
                ..Default::default()
            },
        );
    }
    if let Some(state) = progress.coordinates.get_mut(&id) {
        state.last_error_class = "target_removed".into();
    }
    settle_task(
        progress,
        task,
        UpdateCoverageState::TargetRemoved,
        "",
        &[proof],
        &Utc::now().to_rfc3339(),
    );
}

fn settle_task(
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    coverage: UpdateCoverageState,
    source: &str,
    proof_ids: &[String],
    now: &str,
) {
    let id = coordinate_id(progress, task);
    let marker_key = basis_marker_key(&task.venue, &task.code, &task.period);
    let previous = progress.coordinates.get(&id).map(|state| {
        (
            state.execution_state.as_str().to_string(),
            state.coverage_state.as_str().to_string(),
        )
    });
    if previous
        .as_ref()
        .is_none_or(|(execution, _)| execution != UpdateExecutionState::Settled.as_str())
    {
        if let Some((execution, _)) = previous.as_ref() {
            if let Some(count) = progress.execution_counts.get_mut(execution) {
                *count = count.saturating_sub(1);
            }
        }
        *progress
            .execution_counts
            .entry(UpdateExecutionState::Settled.as_str().to_string())
            .or_default() += 1;
    }
    if previous
        .as_ref()
        .is_none_or(|(_, old)| old != coverage.as_str())
    {
        if let Some((_, old)) = previous.as_ref() {
            if let Some(count) = progress.coverage_counts.get_mut(old) {
                *count = count.saturating_sub(1);
            }
        }
        *progress
            .coverage_counts
            .entry(coverage.as_str().to_string())
            .or_default() += 1;
    }
    let mut resolved_complete = false;
    if let Some(state) = progress.coordinates.get_mut(&id) {
        state.execution_state = UpdateExecutionState::Settled;
        state.coverage_state = coverage;
        state.source = source.to_string();
        state.last_seen_at = now.to_string();
        state.next_retry_at = None;
        // 빠짐(`TargetRemoved`)은 해결이 아니다 — 해결 시각·이전 실패 해결을 찍지 않는다.
        let resolved = coverage.is_complete() && coverage != UpdateCoverageState::TargetRemoved;
        state.resolved_at = resolved.then(|| now.to_string());
        if resolved {
            crate::basis_change::clear_pending(state);
        }
        merge_proof_ids(&mut state.proof_ids, proof_ids);
        resolved_complete = resolved;
    }
    if resolved_complete {
        progress.basis_markers.remove(&marker_key);
    }
    if coverage.is_complete() && coverage != UpdateCoverageState::TargetRemoved {
        if let Some(failure) = progress.failures.get_mut(&task.key) {
            failure.resolved_at = Some(now.to_string());
        }
    }
}

/// A carried `basis_mismatch` hold is already terminal for the provider: a new
/// nightly campaign must settle it without spending KIS calls again until an
/// operator starts a period reset (receiving) or explicitly requests a manual
/// retry. The original basis detail and detected_at survive exactly.
fn settle_basis_hold_task(
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    marker: &UpdateCoordinateState,
    now: &str,
) {
    let id = coordinate_id(progress, task);
    let marker_key = basis_marker_key(&task.venue, &task.code, &task.period);
    let bucket_id = task_bucket_id(progress, task);
    let was_isolated = progress
        .coordinates
        .get(&id)
        .is_some_and(|state| state.was_isolated);
    settle_task(
        progress,
        task,
        UpdateCoverageState::MissingTerminal,
        "kis",
        &[],
        now,
    );
    let state = progress
        .coordinates
        .get_mut(&id)
        .expect("basis hold coordinate");
    if state.basis_change.is_none() {
        state.basis_change = marker.basis_change.clone();
    }
    state.last_error_class = "basis_mismatch".into();
    if state.last_error.is_empty() {
        state.last_error = marker.last_error.clone();
    }
    state.was_isolated = true;
    state.resolved_at = None;
    state.source = "kis".into();
    let last_error = state.last_error.clone();
    let proofs = state.proof_ids.clone();
    progress.basis_markers.remove(&marker_key);
    if !was_isolated {
        progress.errors = progress.errors.saturating_add(1);
    }
    let failure = progress.failures.entry(task.key.clone()).or_default();
    failure.attempts = failure.attempts.saturating_add(1);
    failure.last_error = last_error;
    failure.last_failed_at = now.to_string();
    failure.resolved_at = None;
    record_alert(
        progress,
        &id,
        &bucket_id,
        "basis_mismatch",
        "error",
        None,
        &proofs,
        now,
    );
}

// Shared by the D/W/M/Y loop and the retired-minute stage: a breaker/window stop
// must leave the campaign resumable, never settle it.
fn stop_update_preserving_progress(data_root: &str, progress: &mut UpdateProgress) -> Result<()> {
    progress.running = false;
    progress.execution_settled = false;
    progress.coverage_complete = false;
    if is_yield_stop(&progress.stopped_because) {
        progress.retry_pending = true;
        progress.current.clear();
    }
    progress.updated_at = Utc::now().to_rfc3339();
    progress.finished_at = Some(progress.updated_at.clone());
    recompute_update_totals(progress);
    let now = progress.updated_at.clone();
    record_summary_alert(progress, &now);
    save_update_progress(data_root, progress)
}

fn recompute_update_totals(progress: &mut UpdateProgress) {
    progress.kis_range_counts.clear();
    for journal in progress
        .coordinates
        .values()
        .filter_map(|c| c.kis_pages.as_ref())
    {
        let reason = if journal.cursor.label_unverified {
            "label_unverified"
        } else { journal
            .cursor
            .termination
            .map(|t| match t {
                kis_pages::Termination::RangeComplete => "range_complete",
                kis_pages::Termination::ProviderExhausted => "provider_exhausted",
                kis_pages::Termination::RangeUnverified => "range_unverified",
                kis_pages::Termination::NoProgress => "no_progress",
                kis_pages::Termination::CapReached => "cap_reached",
            })
            .unwrap_or("in_progress") };
        *progress.kis_range_counts.entry(reason.into()).or_default() += 1;
    }
    progress.kis_calls_used = kis_pages::execution_calls(progress);
    progress.kis_calls_remaining = kis_pages::EXECUTION_CAP.saturating_sub(progress.kis_calls_used);

    progress.halt_summary.clear();
    for state in progress.coordinates.values() {
        let label = match state.halt.status.as_str() {
            "halted" => "매매정지·not_expected",
            "not_halted" if !state.coverage_state.is_complete() => "정지 아님·봉 없음",
            "liquidation" if !state.coverage_state.is_complete() => "정리매매·봉 없음(진단 전용)",
            "unverified" if !state.coverage_state.is_complete() => "정지 미확인·봉 없음",
            _ => continue,
        };
        *progress.halt_summary.entry(label.into()).or_default() += 1;
    }

    progress.settled_count = progress
        .execution_counts
        .get(UpdateExecutionState::Settled.as_str())
        .copied()
        .unwrap_or(0);
    progress.isolated_count = progress
        .coordinates
        .values()
        .filter(|state| state.was_isolated)
        .count();
    let complete_coverage = progress
        .coverage_counts
        .iter()
        .filter(|(state, _)| {
            matches!(
                state.as_str(),
                "complete_ls" | "complete_kis" | "no_trade_proved" | "not_expected" | "target_removed"
            )
        })
        .map(|(_, count)| *count)
        .sum::<usize>();
    progress.unresolved_count = progress
        .total
        .saturating_sub(complete_coverage)
        .saturating_add(progress.scope_blocks.len());
    let closed_day_skipped = progress.stopped_because
        == SCHEDULED_CONFIRMED_CLOSED_DAY_REASON
        && progress.total == 0
        && !progress.skipped_closed_days.is_empty();
    progress.coverage_complete = (progress.total > 0
        && progress.done == progress.total
        && complete_coverage == progress.total
        && progress.scope_blocks.is_empty())
        || (closed_day_skipped && progress.scope_blocks.is_empty());
    progress.execution_settled = progress.done == progress.total
        && progress.settled_count == progress.total
        && progress.scope_blocks.is_empty();
}

fn record_summary_alert(progress: &mut UpdateProgress, now: &str) {
    // Expected label holds remain unresolved, but are not collection failures.
    // Derive the count after worker records merge, rather than counting alerts
    // independently in each worker (which would lose or duplicate coordinates).
    let held = progress.coordinates.values().filter(|state| {
        state.execution_state == UpdateExecutionState::Settled
            && state.coverage_state == UpdateCoverageState::MissingRetryable
            && state.last_error_class == "label_unverified"
    }).count();
    let campaign = format!("campaign:{}", progress.campaign_id);
    let bucket = progress.target_date.clone();
    let hold_key = format!("{campaign}:{bucket}:label_unverified");
    if held > 0 {
        record_alert(progress, &campaign, &bucket, "label_unverified", "warning", None, &[], now);
        progress.alerts.get_mut(&hold_key).expect("hold summary").count = held as u64;
    } else {
        progress.alerts.remove(&hold_key);
    }
    let failures = progress.unresolved_count.saturating_sub(held);
    if failures == 0 {
        progress.summary_alert = None;
        return;
    }
    progress.summary_alert = Some(UpdateAlert {
        key: format!("{}:unresolved_summary", progress.campaign_id),
        severity: "error".to_string(),
        coordinate: format!("campaign:{}", progress.campaign_id),
        bucket_id: progress.target_date.clone(),
        error_class: "unresolved_summary".to_string(),
        first_seen: now.to_string(),
        last_seen: now.to_string(),
        count: failures as u64,
        next_retry_at: None,
        proof_ids: progress
            .coordinates
            .values()
            .flat_map(|state| state.proof_ids.iter().cloned())
            .take(20)
            .collect(),
    });
}

enum TaskDisposition {
    Settled,
    Breaker,
    WindowDeferred,
    /// BT #68: the coordinate persisted a retry time that still fits the window.
    /// A parallel worker returns instead of sleeping on its coordinate lock and
    /// collection slot; `parallel_update::run` re-dispatches it once due.
    RetryWait,
}

enum PersistedRetry {
    Ready,
    Deferred,
    Wait,
}

/// BT #158: bounded exponential breaker backoff (seconds). A real provider-wide
/// outage retries without human action; each retry count/time is durable.
const PROVIDER_BREAKER_BACKOFF_SECS: [u64; 5] = [60, 300, 900, 1800, 3600];

fn provider_breaker_backoff(attempt: u32) -> chrono::Duration {
    let index = (attempt.saturating_sub(1) as usize).min(PROVIDER_BREAKER_BACKOFF_SECS.len() - 1);
    chrono::Duration::seconds(PROVIDER_BREAKER_BACKOFF_SECS[index] as i64)
}

pub(super) fn open_provider_breaker(progress: &mut UpdateProgress, now: chrono::DateTime<Utc>) {
    progress.stopped_because = "provider_breaker".to_string();
    progress.retry_pending = true;
    progress.breaker_retry_count = progress.breaker_retry_count.saturating_add(1);
    let due = now + provider_breaker_backoff(progress.breaker_retry_count);
    progress.breaker_next_retry_at = Some(due.to_rfc3339());
}

fn breaker_retry_due_at(progress: &UpdateProgress) -> Option<chrono::DateTime<Utc>> {
    progress
        .breaker_next_retry_at
        .as_deref()
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(|at| at.with_timezone(&Utc))
}

fn breaker_next_fire_passed(progress: &UpdateProgress, now: chrono::DateTime<Utc>) -> bool {
    let Some(target) = parse_target_date(&progress.target_date) else {
        return false;
    };
    let venues = if progress.venues.is_empty() {
        default_update_venues()
    } else {
        progress.venues.clone()
    };
    let now_kst = now.with_timezone(&crate::util::kst_offset()).naive_local();
    venues
        .iter()
        .map(|venue| {
            next_fire_after(target, parse_hhmm(&venue_update_time(venue)))
        })
        .min()
        .is_some_and(|next| now_kst >= next)
}

fn load_breaker_retry_update(
    data_root: &str,
    now: chrono::DateTime<Utc>,
) -> Option<(Vec<String>, Vec<String>, u64, NaiveDate, Option<ScheduledFireOrigin>)> {
    let progress = parallel_update::load(data_root).ok()?;
    if progress.stopped_because != "provider_breaker" || !progress.retry_pending {
        return None;
    }
    if breaker_next_fire_passed(&progress, now) {
        return None;
    }
    if now < breaker_retry_due_at(&progress)? {
        return None;
    }
    let fire_date = parse_target_date(&progress.target_date)?;
    let venues = if progress.venues.is_empty() {
        default_update_venues()
    } else {
        progress.venues.clone()
    };
    let periods = if progress.periods.is_empty() {
        parse_periods_arg(None)
    } else {
        progress.periods.clone()
    };
    let throttle_ms = if progress.throttle_ms == 0 {
        250
    } else {
        progress.throttle_ms
    };
    Some((venues, periods, throttle_ms, fire_date, progress.scheduled_fire))
}

#[cfg(test)]
fn resume_breaker_update_if_due_at(
    state: &Arc<EngineState>,
    now: chrono::DateTime<Utc>,
) -> bool {
    if update_resume_blocked(&state.data_root) {
        return false;
    }
    match load_breaker_retry_update(&state.data_root, now) {
        Some((venues, periods, throttle_ms, fire_date, scheduled_fire)) => {
            spawn_breaker_retry_update(
                state.clone(),
                venues,
                periods,
                throttle_ms,
                fire_date,
                scheduled_fire,
            )
        }
        None => false,
    }
}

static BREAKER_TIMERS: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

#[cfg(test)]
fn breaker_timer_count_for(root: &str) -> usize {
    let prefix = format!("{root}|");
    BREAKER_TIMERS
        .lock()
        .unwrap()
        .iter()
        .filter(|key| key.starts_with(&prefix))
        .count()
}

fn schedule_breaker_retry_if_needed(state: &Arc<EngineState>, progress: &UpdateProgress) {
    if progress.stopped_because != "provider_breaker" || !progress.retry_pending {
        return;
    }
    if breaker_next_fire_passed(progress, Utc::now()) {
        return;
    }
    let Some(due) = breaker_retry_due_at(progress) else {
        return;
    };
    schedule_breaker_retry_timer(state.clone(), due);
}

fn breaker_admission_blocked(root: &str) -> bool {
    collection_gate::paused(root)
        || collection_gate::admission_blocked(root)
        || update_is_running()
}

async fn wait_until_breaker_admission(root: &str) {
    let wake = collection_gate::changed(root);
    let notified = wake.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    if !breaker_admission_blocked(root) || collection_gate::is_shutting_down(root) {
        return;
    }
    tokio::select! {
        _ = &mut notified => {}
        _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
    }
}

async fn wait_for_breaker_signal(root: &str, timeout: std::time::Duration) {
    let wake = collection_gate::changed(root);
    let notified = wake.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    tokio::select! {
        _ = &mut notified => {}
        _ = tokio::time::sleep(timeout) => {}
    }
}

fn schedule_breaker_retry_timer(state: Arc<EngineState>, due: chrono::DateTime<Utc>) {
    let root = state.data_root.clone();
    let key = format!("{root}|{}", due.to_rfc3339());
    {
        let mut timers = BREAKER_TIMERS.lock().unwrap();
        if !timers.insert(key.clone()) {
            return;
        }
    }
    tokio::spawn(async move {
        'timer: loop {
            if collection_gate::is_shutting_down(&root) {
                break;
            }
            if breaker_admission_blocked(&root) {
                wait_until_breaker_admission(&root).await;
                continue;
            }
            let now = Utc::now();
            if now < due {
                wait_for_breaker_signal(&root, (due - now).to_std().unwrap_or_default()).await;
                continue;
            }
            let Some((venues, periods, throttle_ms, fire_date, scheduled_fire)) =
                load_breaker_retry_update(&root, now)
            else {
                match parallel_update::load(&root) {
                    Ok(progress) => {
                        if breaker_next_fire_passed(&progress, Utc::now()) {
                            break;
                        }
                        let same = progress.stopped_because == "provider_breaker"
                            && progress.retry_pending
                            && breaker_retry_due_at(&progress) == Some(due);
                        if !same {
                            break;
                        }
                    }
                    Err(_) => {}
                }
                wait_for_breaker_signal(&root, std::time::Duration::from_secs(30)).await;
                continue;
            };
            if breaker_admission_blocked(&root) {
                continue;
            }
            if !spawn_breaker_retry_update(
                state.clone(),
                venues,
                periods,
                throttle_ms,
                fire_date,
                scheduled_fire,
            ) {
                wait_for_breaker_signal(&root, std::time::Duration::from_secs(30)).await;
                continue;
            }
            // The attempt only counts when admission actually starts the
            // campaign and its checkpoint leaves this breaker state. Failed
            // admission keeps this timer slot and retries on release/backoff.
            loop {
                if collection_gate::is_shutting_down(&root) {
                    break 'timer;
                }
                if let Ok(progress) = parallel_update::load(&root) {
                    let same = progress.stopped_because == "provider_breaker"
                        && progress.retry_pending
                        && breaker_retry_due_at(&progress) == Some(due);
                    if !same {
                        break 'timer;
                    }
                }
                if !update_is_running() {
                    if breaker_admission_blocked(&root) {
                        wait_until_breaker_admission(&root).await;
                    } else {
                        wait_for_breaker_signal(&root, std::time::Duration::from_secs(30)).await;
                    }
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
        BREAKER_TIMERS.lock().unwrap().remove(&key);
    });
}

fn retry_delay(
    timing: &UpdateTiming,
    kind: UpdateErrorKind,
    attempts: u32,
    retry_after_secs: Option<u64>,
) -> std::time::Duration {
    let configured = match kind {
        UpdateErrorKind::Transient => {
            timing.transient_retry[(attempts.saturating_sub(1) as usize).min(1)]
        }
        _ => timing.deterministic_retry,
    };
    configured.max(std::time::Duration::from_secs(
        retry_after_secs.unwrap_or_default(),
    ))
}

fn error_kind_from_class(error_class: &str) -> UpdateErrorKind {
    match error_class {
        "storage_pending" => UpdateErrorKind::StorageUnavailable,
        "generation_busy" => UpdateErrorKind::GenerationBusy,
        "provider_transient" | "credential_unavailable" => UpdateErrorKind::Transient,
        "provider_global" => UpdateErrorKind::Global,
        "recovery_conflict" => UpdateErrorKind::RecoveryConflict,
        _ => UpdateErrorKind::Deterministic,
    }
}

fn kis_attempt_limit(kind: UpdateErrorKind) -> u32 {
    match kind {
        UpdateErrorKind::Transient => 3,
        UpdateErrorKind::Deterministic => 2,
        _ => 1,
    }
}

fn persisted_attempt_error(state: &UpdateCoordinateState) -> UpdateAttemptError {
    UpdateAttemptError {
        kind: error_kind_from_class(&state.last_error_class),
        error_class: state.last_error_class.clone(),
        message: state.last_error.clone(),
        retry_after_secs: retry_after_seconds(&state.last_error),
        proof_ids: state.proof_ids.clone(),
        basis_change: state.basis_change.as_ref().map(|b| crate::basis_change::BasisChangeDetail {
            reference_bucket: b.reference_bucket.clone(),
            ratio: b.ratio,
            issue_kind: b.issue_kind.clone(),
        }),
    }
}

fn persisted_retry_remaining(
    next_retry_at: Option<&str>,
    now: chrono::DateTime<Utc>,
) -> std::time::Duration {
    next_retry_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|retry_at| retry_at.with_timezone(&Utc) - now)
        .and_then(|remaining| remaining.to_std().ok())
        .unwrap_or_default()
}

async fn honor_persisted_retry_wait(
    data_root: &str,
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    timing: &UpdateTiming,
    started: std::time::Instant,
) -> Result<PersistedRetry> {
    let id = coordinate_id(progress, task);
    let Some(state) = progress.coordinates.get(&id) else {
        return Ok(PersistedRetry::Ready);
    };
    if !matches!(
        state.execution_state,
        UpdateExecutionState::LsRetryWait | UpdateExecutionState::KisRetryWait
    ) {
        return Ok(PersistedRetry::Ready);
    }
    let remaining = persisted_retry_remaining(state.next_retry_at.as_deref(), Utc::now());
    if remaining.is_zero() {
        return Ok(PersistedRetry::Ready);
    }
    if timing
        .window
        .is_some_and(|window| tokio::time::Instant::from_std(started).elapsed() + remaining >= window)
    {
        let now = Utc::now().to_rfc3339();
        let proof_ids = state.proof_ids.clone();
        let next_retry_at = state.next_retry_at.clone();
        record_alert(
            progress,
            &id,
            &task_bucket_id(progress, task),
            "window_exceeded",
            "error",
            next_retry_at,
            &proof_ids,
            &now,
        );
        progress.stopped_because = "window_exceeded".to_string();
        progress.retry_pending = true;
        progress.next_key = task.key.clone();
        save_update_progress_async(data_root, progress).await?;
        return Ok(PersistedRetry::Deferred);
    }
    if parallel_update::in_worker() {
        return Ok(PersistedRetry::Wait);
    }
    Ok(tokio::select! {
        _ = collection_gate::wait_for_shutdown(data_root) => PersistedRetry::Deferred,
        _ = tokio::time::sleep(remaining) => PersistedRetry::Ready,
    })
}

/// The provider has not necessarily failed: only this coordinate's ledger
/// admission/commit was contended. Keep provider budgets and proof rules intact.
fn settle_generation_busy(
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    source: &str,
    provider_attempt: Option<(UpdateProvider, u32)>,
    detail: &str,
) {
    let now = Utc::now().to_rfc3339();
    let id = coordinate_id(progress, task);
    let bucket_id = task_bucket_id(progress, task);
    let first_isolation = progress
        .coordinates
        .get(&id)
        .is_none_or(|state| !state.was_isolated);
    settle_task(
        progress,
        task,
        UpdateCoverageState::MissingRetryable,
        source,
        &[],
        &now,
    );
    let state = progress
        .coordinates
        .entry(id.clone())
        .or_insert_with(|| UpdateCoordinateState {
            campaign_id: progress.campaign_id.clone(),
            asset: "equity".into(),
            market: "kr".into(),
            venue: task.venue.clone(),
            symbol: task.code.clone(),
            timeframe: task.period.clone(),
            bucket_id: bucket_id.clone(),
            first_seen_at: now.clone(),
            ..UpdateCoordinateState::default()
        });
    state.execution_state = UpdateExecutionState::Settled;
    state.coverage_state = UpdateCoverageState::MissingRetryable;
    state.source = source.into();
    state.last_seen_at = now.clone();
    state.last_error_class = "generation_busy".into();
    state.last_error = detail.chars().take(512).collect();
    state.next_retry_at = None;
    state.resolved_at = None;
    state.was_isolated = true;
    match provider_attempt {
        Some((UpdateProvider::Ls, attempts)) => state.ls_attempts = attempts,
        Some((UpdateProvider::Kis, attempts)) => state.kis_attempts = attempts,
        None => {}
    }
    if first_isolation {
        progress.errors = progress.errors.saturating_add(1);
    }
    let failure = progress.failures.entry(task.key.clone()).or_default();
    failure.attempts = failure.attempts.saturating_add(1);
    failure.last_error = state.last_error.clone();
    failure.last_failed_at = now.clone();
    failure.resolved_at = None;
    record_alert(
        progress,
        &id,
        &bucket_id,
        "generation_busy",
        "error",
        None,
        &[],
        &now,
    );
    progress.retry_pending = true;
}

fn retire_kr_minute(progress: &mut UpdateProgress, id: &str) {
    let state = progress.coordinates.get_mut(id).expect("minute coordinate");
    state.minute_policy_execution.get_or_insert(state.execution_state);
    state.execution_state = UpdateExecutionState::Settled;
}

// D and 1m legs run before W/M/Y legs so the campaign execution cap cannot
// starve the daily/minute lane. New manifests are ordered before hashing/freeze.
fn update_period_rank(period: &str) -> u8 {
    if period == "D" {
        0
    } else if minute_ncnt(period).is_some() {
        1
    } else {
        2
    }
}

/// Within daily (`D`) legs, keep the existing `krx -> nxt` priority.
/// Within minute (`1m`) and period (`W`/`M`/`Y`) legs, run the smaller `nxt`
/// venue (~601 symbols) before `krx` (~4,308 symbols) so a 16h+ `krx:1m`
/// sweep cannot starve `nxt:1m` for the rest of the day (BT #68).
fn update_venue_rank(period: &str, venue: &str) -> u8 {
    let rank = update_period_rank(period);
    let v = normalize_venue(venue);
    if rank == 0 {
        match v {
            "krx" => 0,
            "nxt" => 1,
            _ => 2,
        }
    } else {
        match v {
            "nxt" => 0,
            "krx" => 1,
            _ => 2,
        }
    }
}

fn prioritize_daily_family(tasks: &mut [UpdateTask]) {
    tasks.sort_by_key(|task| {
        (
            update_period_rank(&task.period),
            update_venue_rank(&task.period, &task.venue),
            task.key.clone(),
        )
    });
}

/// Order the frozen list, then hash that order. The denominator hash must cover
/// the same bytes `freeze_work` stores, or the checkpoint's `frozen_work_ref`
/// never equals `denominator.coordinates_hash` (`manifest_hash_mismatch`).
fn ordered_coordinates_hash(tasks: &mut [UpdateTask]) -> Result<String> {
    prioritize_daily_family(tasks);
    Ok(crate::calendar_contract::hash(&serde_json::to_vec(&*tasks)?))
}

// A retired coordinate belongs to its original venue and trading date. Save it
// before replacing the active campaign, whose keyed journals may be cleaned up.
fn preserve_retired_kr_minutes(root: &str, previous: &UpdateProgress) -> Result<()> {
    let directory = store_dir(root).join("minute-carry");
    for (id, coordinate) in &previous.coordinates {
        if coordinate.minute_policy_execution.is_none() || coordinate.coverage_state.is_complete() {
            continue;
        }
        anyhow::ensure!(coordinate.timeframe == "1m" && parse_target_date(&coordinate.bucket_id).is_some(),
            "invalid retired minute coordinate");
        let hash = crate::util::sha256_hex(id.as_bytes());
        let path = directory.join(format!("{}-{hash}.json", coordinate.bucket_id));
        if path.try_exists()? {
            continue; // an interrupted replacement may already have saved this coordinate
        }
        let checkpoint = UpdateProgress {
            campaign_id: previous.campaign_id.clone(),
            target_date: coordinate.bucket_id.clone(),
            coordinates: BTreeMap::from([(id.clone(), coordinate.clone())]),
            ..Default::default()
        };
        crate::backfill_util::write_atomic(&path, &serde_json::to_string(&checkpoint)?)?;
    }
    Ok(())
}

async fn resume_retired_kr_minutes<E: UpdateExecutor>(
    root: &str,
    executor: &mut E,
    timing: &UpdateTiming,
    started: std::time::Instant,
    progress: &mut UpdateProgress,
) -> Result<()> {
    let paths = match std::fs::read_dir(store_dir(root).join("minute-carry")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut paths = paths.map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort();
    for path in paths.into_iter().filter(|path| path.extension().is_some_and(|ext| ext == "json")) {
        if collection_gate::automatic_collection_paused(root) || collection_gate::is_shutting_down(root) {
            break;
        }
        if let Some(reason) = update_yield_reason(root) {
            if progress.stopped_because.is_empty() {
                progress.stopped_because = reason.into();
            }
            break;
        }
        let mut checkpoint: UpdateProgress = serde_json::from_slice(&std::fs::read(&path)?)?;
        let (_, coordinate) = checkpoint.coordinates.first_key_value().context("empty minute carry checkpoint")?;
        let task = UpdateTask {
            venue: coordinate.venue.clone(),
            code: coordinate.symbol.clone(),
            period: coordinate.timeframe.clone(),
            key: completed_key(&coordinate.venue, &coordinate.symbol, &coordinate.timeframe),
            catch_up: None,
        };
        let id = coordinate_id(&checkpoint, &task);
        anyhow::ensure!(task.period == "1m" && checkpoint.coordinates.len() == 1
            && checkpoint.coordinates.contains_key(&id), "invalid minute carry checkpoint");
        if coordinate.coverage_state.is_complete() {
            std::fs::remove_file(path)?;
            continue;
        }
        if !kr_minute_leg_admitted(root, &task.venue, &task.code, &task.period) {
            continue;
        }
        let coordinate = checkpoint.coordinates.get_mut(&id).expect("validated carry coordinate");
        if let Some(execution) = coordinate.minute_policy_execution.take() {
            coordinate.execution_state = execution;
        }
        let outcome = KIS_PAGE_CHECKPOINT.scope(
            path.clone(), run_one_update_task(root, &mut checkpoint, &task, executor, timing, started),
        ).await;
        let settled = match outcome {
            Ok(TaskDisposition::Settled) => true,
            Ok(disposition) => {
                if matches!(disposition, TaskDisposition::Breaker) {
                    let bucket = task_bucket_id(&checkpoint, &task);
                    let proofs = checkpoint.coordinates.get(&id)
                        .map(|state| state.proof_ids.clone()).unwrap_or_default();
                    let now = Utc::now();
                    record_alert(
                        progress,
                        &id,
                        &bucket,
                        "provider_global",
                        "critical",
                        None,
                        &proofs,
                        &now.to_rfc3339(),
                    );
                    open_provider_breaker(progress, now);
                }
                if !checkpoint.stopped_because.is_empty() {
                    progress.stopped_because = checkpoint.stopped_because.clone();
                }
                false
            }
            Err(error) => {
                // One deferred carry coordinate must not block every other one
                // on each run; its checkpoint keeps the cursor for the next run.
                tracing::warn!(coordinate = %task.key, "retired KR minute resume deferred: {error:#}");
                false
            }
        };
        if checkpoint.coordinates[&id].coverage_state.is_complete() {
            std::fs::remove_file(path)?;
        } else {
            crate::backfill_util::write_atomic(&path, &serde_json::to_string(&checkpoint)?)?;
        }
        if settled {
            if !timing.throttle.is_zero() {
                tokio::select! {
                    _ = collection_gate::wait_for_shutdown(root) => break,
                    _ = tokio::time::sleep(timing.throttle) => {}
                }
            }
            continue;
        }
        if !progress.stopped_because.is_empty()
            || collection_gate::automatic_collection_paused(root)
            || collection_gate::is_shutting_down(root)
        {
            break;
        }
    }
    Ok(())
}

async fn run_one_update_task<E: UpdateExecutor>(
    data_root: &str,
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    executor: &mut E,
    timing: &UpdateTiming,
    started: std::time::Instant,
) -> Result<TaskDisposition> {
    let leg_timing = Arc::new(LegTiming::default());
    if let Some(wait) = parallel_update::worker_scheduler_wait() {
        leg_timing.add_lock_slot_wait(wait);
    }
    let lock = collection_gate::coordinate_lock(data_root, &task.venue, &task.period, &task.code);
    let lock_wait = std::time::Instant::now();
    let _coordinate = if parallel_update::in_worker() {
        None
    } else {
        Some(lock.lock().await)
    };
    leg_timing.add_lock_slot_wait(lock_wait.elapsed());
    if collection_gate::is_shutting_down(data_root) {
        return Ok(TaskDisposition::WindowDeferred);
    }
    if parallel_update::recover_committed_async(data_root, progress, task).await? {
        return Ok(TaskDisposition::Settled);
    }
    // PLAN-v0.3 §3.3 레그 직전 판정: 수집 대상에서 빠졌거나 휴지통이면 공급자를 부르지
    // 않고 `target_removed` 로 정산한다(분모에 남고 동결 계획·해시는 그대로).
    if let Some(proof) = (!timing.manual).then(|| kr_leg_removed(data_root, &task.code)).flatten() {
        settle_target_removed(progress, task, proof);
        return Ok(TaskDisposition::Settled);
    }
    let slot_wait = std::time::Instant::now();
    let _slot = if let Some(state) = executor
        .collection_state()
        .filter(|_| !parallel_update::in_worker())
    {
        match collection_gate::enter(state, &task.period, timing.window.map(|w| started + w)).await
        {
            Some(slot) => Some(slot),
            None if collection_gate::is_shutting_down(data_root) => {
                return Ok(TaskDisposition::WindowDeferred);
            }
            None => {
                progress.stopped_because = "collection_wait_window_exceeded".into();
                progress.retry_pending = true;
                return Ok(TaskDisposition::WindowDeferred);
            }
        }
    } else {
        None
    };
    leg_timing.add_lock_slot_wait(slot_wait.elapsed());
    if timing.window.is_some_and(|w| tokio::time::Instant::from_std(started).elapsed() >= w) {
        progress.stopped_because = "window_exceeded".into();
        return Ok(TaskDisposition::WindowDeferred);
    }
    let permit_wait = std::time::Instant::now();
    let mut admission = None;
    for retry in 0..=GENERATION_BUSY_RETRY_MS.len() {
        match executor.coordinate_write(data_root, task) {
            Ok(permit) => {
                admission = Some(permit);
                break;
            }
            Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
                if retry == GENERATION_BUSY_RETRY_MS.len() {
                    if timing.manual {
                        return Err(error.into());
                    }
                    settle_generation_busy(progress, task, "", None, &error.to_string());
                    return Ok(TaskDisposition::Settled);
                }
                tokio::time::sleep(executor.contention_retry_delay(retry)).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
    leg_timing.add_lock_slot_wait(permit_wait.elapsed());
    let _ledger_permit = admission.expect("bounded admission loop returns or settles");
    let bucket_id = task_bucket_id(progress, task);
    if !progress
        .coordinates
        .contains_key(&coordinate_id(progress, task))
    {
        *progress
            .coverage_counts
            .entry(UpdateCoverageState::default().as_str().into())
            .or_default() += 1;
    }
    let marker_key = basis_marker_key(&task.venue, &task.code, &task.period);
    let carried_marker = progress.basis_markers.get(&marker_key).cloned();
    progress
        .coordinates
        .entry(coordinate_id(progress, task))
        .or_insert_with(|| {
            let mut state = UpdateCoordinateState {
                campaign_id: progress.campaign_id.clone(),
                asset: "equity".into(),
                market: "kr".into(),
                venue: task.venue.clone(),
                symbol: task.code.clone(),
                timeframe: task.period.clone(),
                bucket_id,
                ..Default::default()
            };
            if let Some(marker) = carried_marker.as_ref() {
                state.basis_change = marker.basis_change.clone();
                if matches!(
                    marker.last_error_class.as_str(),
                    "basis_mismatch" | "period_reset_receiving"
                ) {
                    state.last_error_class = marker.last_error_class.clone();
                    state.last_error = marker.last_error.clone();
                }
                state.was_isolated = marker.was_isolated;
                state.coverage_state = if marker.coverage_state.is_complete() {
                    UpdateCoverageState::MissingRetryable
                } else {
                    marker.coverage_state
                };
            }
            state
        });
    let id = coordinate_id(progress, task);
    let now = Utc::now().to_rfc3339();
    let coordinate = crate::candle_wal::coordinate(
        data_root,
        &csv_path(data_root, &task.venue, &task.period, &task.code),
    )?;
    if !timing.manual
        && carried_marker
            .as_ref()
            .is_some_and(|marker| marker.last_error_class == "basis_mismatch")
        && progress
            .coordinates
            .get(&id)
            .is_some_and(|state| !state.coverage_state.is_complete())
        && matches!(period_reset::receiving(data_root, &coordinate), Ok(false))
    {
        let marker = carried_marker.as_ref().expect("carried marker checked");
        settle_basis_hold_task(progress, task, marker, &now);
        save_update_progress_async(data_root, progress).await?;
        return Ok(TaskDisposition::Settled);
    }
    let target_date = task_target_date(progress, task).to_string();
    if !kr_minute_leg_admitted(data_root, &task.venue, &task.code, &task.period) {
        retire_kr_minute(progress, &id);
        return Ok(TaskDisposition::Settled);
    }
    // U5: restart old LS checkpoints on the KIS branch, preserving stored rows.
    let resume_kis = progress.coordinates.get(&id).is_some_and(|state| {
        matches!(
            state.execution_state,
            UpdateExecutionState::KisQueued
                | UpdateExecutionState::KisInflight
                | UpdateExecutionState::KisRetryWait
        )
    });
    if task.code.len() != 6 || !task.code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        *progress
            .fallback_counts
            .entry("invalid_domestic_equity_code".into())
            .or_default() += 1;
        settle_task(
            progress,
            task,
            UpdateCoverageState::FallbackUnsupported,
            "none",
            &[],
            &Utc::now().to_rfc3339(),
        );
        return Ok(TaskDisposition::Settled);
    }

    if minute_ncnt(&task.period).is_some() && task.period != "1m" {
        let now = Utc::now().to_rfc3339();
        let proof_ids = vec![];
        record_alert(
            progress,
            &id,
            &task_bucket_id(progress, task),
            "fallback_unsupported",
            "error",
            None,
            &proof_ids,
            &now,
        );
        settle_task(
            progress,
            task,
            UpdateCoverageState::FallbackUnsupported,
            "none",
            &proof_ids,
            &now,
        );
        *progress
            .fallback_counts
            .entry("unsupported".to_string())
            .or_default() += 1;
        return Ok(TaskDisposition::Settled);
    }

    if !resume_kis {
        {
            let state = progress
                .coordinates
                .get_mut(&id)
                .expect("primary KIS coordinate");
            state.execution_state = UpdateExecutionState::KisQueued;
            state.source = "kis".to_string();
            state.next_retry_at = None;
        }
        *progress
            .fallback_counts
            .entry("kis_queued".to_string())
            .or_default() += 1;
        save_update_progress_async(data_root, progress).await?;
    }

    match honor_persisted_retry_wait(data_root, progress, task, timing, started).await? {
        PersistedRetry::Ready => {}
        PersistedRetry::Deferred => return Ok(TaskDisposition::WindowDeferred),
        PersistedRetry::Wait => return Ok(TaskDisposition::RetryWait),
    }

    let mut attempts = progress.coordinates[&id].kis_attempts;
    if let Some(state) = progress.coordinates.get(&id) {
        let persisted = persisted_attempt_error(state);
        if matches!(
            state.execution_state,
            UpdateExecutionState::KisInflight | UpdateExecutionState::KisRetryWait
        ) && attempts >= kis_attempt_limit(persisted.kind)
        {
            let now = Utc::now().to_rfc3339();
            if persisted.kind == UpdateErrorKind::Global {
                // BT #158: a provider breaker retry starts the blocked coordinate
                // fresh instead of treating the breaker itself as an attempt.
                let state = progress.coordinates.get_mut(&id).expect("coordinate");
                state.execution_state = UpdateExecutionState::KisQueued;
                state.kis_attempts = 0;
                state.next_retry_at = None;
                attempts = 0;
            } else {
                let severity = "error";
                record_alert(
                    progress,
                    &id,
                    &task_bucket_id(progress, task),
                    &persisted.error_class,
                    severity,
                    None,
                    &persisted.proof_ids,
                    &now,
                );
                if persisted.kind == UpdateErrorKind::Transient {
                    // A single transient error is coordinate-local, never a
                    // global provider breaker.
                    settle_task(
                        progress,
                        task,
                        UpdateCoverageState::MissingRetryable,
                        "kis",
                        &persisted.proof_ids,
                        &now,
                    );
                    progress.retry_pending = true;
                    return Ok(TaskDisposition::Settled);
                }
                settle_task(
                    progress,
                    task,
                    UpdateCoverageState::MissingTerminal,
                    "kis",
                    &persisted.proof_ids,
                    &now,
                );
                *progress
                    .fallback_counts
                    .entry("kis_failed".to_string())
                    .or_default() += 1;
                return Ok(TaskDisposition::Settled);
            }
        }
    }
    loop {
        if collection_gate::is_shutting_down(data_root) {
            return Ok(TaskDisposition::WindowDeferred);
        }
        if (minute_ncnt(&task.period).is_some() && collection_gate::paused(data_root))
            || collection_gate::maintenance_requested(data_root)
        {
            progress.stopped_because = "collectors_paused".into();
            return Ok(TaskDisposition::WindowDeferred);
        }
        if minute_ncnt(&task.period).is_some() {
            if let Some(reason) = update_yield_reason(data_root) {
                progress.stopped_because = reason.into();
                return Ok(TaskDisposition::WindowDeferred);
            }
        }
        if !kr_minute_leg_admitted(data_root, &task.venue, &task.code, &task.period) {
            retire_kr_minute(progress, &id);
            return Ok(TaskDisposition::Settled);
        }
        if attempts + progress.coordinates[&id].halt.attempts >= 3 {
            settle_task(
                progress,
                task,
                UpdateCoverageState::MissingTerminal,
                "kis",
                &[],
                &Utc::now().to_rfc3339(),
            );
            return Ok(TaskDisposition::Settled);
        }
        attempts = attempts.saturating_add(1);
        {
            let state = progress.coordinates.get_mut(&id).expect("coordinate");
            if state.manual_retry_id.is_some() && state.kis_pages.is_none() {
                let total = state.manual_retry_total_remaining.unwrap_or(0);
                let kis = state.manual_retry_kis_remaining.unwrap_or(0);
                if total == 0 || kis == 0 {
                    progress.stopped_because = "manual_retry_budget_exhausted".into();
                    progress.retry_pending = true;
                    save_update_progress_async(data_root, progress).await?;
                    return Ok(TaskDisposition::WindowDeferred);
                }
                state.manual_retry_total_remaining = Some(total - 1);
                state.manual_retry_kis_remaining = Some(kis - 1);
            }
            executor.set_physical_cap(None);
            common_engine::issue_commit_intent(&mut state.commit_intent);
            state.execution_state = UpdateExecutionState::KisInflight;
            state.kis_attempts = attempts;
        }
        save_update_progress_async(data_root, progress).await?;
        let intent = progress
            .coordinates
            .get(&id)
            .and_then(|s| s.commit_intent.clone())
            .unwrap_or_default();
        let outcome = with_collection_scope(
            intent,
            halt::provider_scope(
                !timing.manual && halt::applicable(progress, task),
                LEG_TIMING.scope(leg_timing.clone(), executor.execute_kis(task, &target_date, progress)),
            ),
        )
        .await;
        match halt::empty_outcome(
            !timing.manual,
            progress,
            task,
            require_stored_target(
                data_root,
                progress,
                task,
                &*executor,
                UpdateProvider::Kis,
                outcome,
            ),
        ) {
            Ok(UpdateProviderSuccess::ProviderGap{rows,proof_ids,unhandled,excluded}) => {
                let coverage=if unhandled>0 {UpdateCoverageState::ProviderGapUnhandled} else {UpdateCoverageState::ProviderGapExcluded};
                let id=coordinate_id(progress,task);
                if let Some(state)=progress.coordinates.get_mut(&id) {
                    state.provider_bad_rows=proof_ids;state.provider_gap_unhandled_count=unhandled;state.provider_gap_excluded_count=excluded;
                }
                settle_task(progress,task,coverage,"kis",&[],&Utc::now().to_rfc3339());
                tracing::warn!(coordinate=%task.key,normal_stored=rows,unhandled_gaps=unhandled,excluded_gaps=excluded,"provider row gaps retained after traversal");
                return Ok(TaskDisposition::Settled);
            }
            Ok(UpdateProviderSuccess::Complete { rows, proof_ids }) => {
                let now = Utc::now().to_rfc3339();
                settle_task(
                    progress,
                    task,
                    UpdateCoverageState::CompleteKis,
                    "kis",
                    &proof_ids,
                    &now,
                );
                *progress
                    .fallback_counts
                    .entry("kis_succeeded".to_string())
                    .or_default() += 1;
                tracing::warn!(
                    "candle daily update {} collected from KIS ({rows} stored rows)",
                    task.key
                );
                return Ok(TaskDisposition::Settled);
            }
            Ok(UpdateProviderSuccess::NoTradeProved { proof_ids }) => {
                let now = Utc::now().to_rfc3339();
                settle_task(
                    progress,
                    task,
                    UpdateCoverageState::NoTradeProved,
                    "kis",
                    &proof_ids,
                    &now,
                );
                *progress
                    .fallback_counts
                    .entry("kis_no_trade_proved".to_string())
                    .or_default() += 1;
                return Ok(TaskDisposition::Settled);
            }
            Err(error) => {
                if error.error_class == "core_engine_shutting_down" {
                    // Not a provider failure: no count, quarantine, breaker or
                    // 1m retirement. The reserved attempt is returned and the
                    // coordinate resumes from its journal next start.
                    let state = progress.coordinates.get_mut(&id).expect("coordinate");
                    state.commit_intent = None;
                    state.kis_attempts = attempts.saturating_sub(1);
                    state.execution_state = UpdateExecutionState::KisQueued;
                    save_update_progress_async(data_root, progress).await?;
                    return Ok(TaskDisposition::WindowDeferred);
                }
                if error.error_class == "minute_collection_not_admitted" {
                    let state = progress.coordinates.get_mut(&id).expect("coordinate");
                    state.commit_intent = None;
                    state.kis_attempts = attempts.saturating_sub(1);
                    state.execution_state = UpdateExecutionState::KisQueued;
                    retire_kr_minute(progress, &id);
                    save_update_progress_async(data_root, progress).await?;
                    return Ok(TaskDisposition::Settled);
                }
                if error.error_class == "label_unverified" {
                    let state = progress.coordinates.get_mut(&id).expect("coordinate");
                    state.last_error_class = error.error_class.clone();
                    state.last_error = format!("라벨 미확인 보류: {}", error.message);
                    // Settled for this campaign, still eligible for collection in
                    // the next campaign. No isolation, retry wait or failure count.
                    settle_task(
                        progress, task, UpdateCoverageState::MissingRetryable,
                        "kis", &error.proof_ids, &Utc::now().to_rfc3339(),
                    );
                    return Ok(TaskDisposition::Settled);
                }
                if !timing.manual
                    && error.error_class == "provider_empty"
                    && halt::check_empty(data_root, progress, task, executor).await?
                {
                    return Ok(TaskDisposition::Settled);
                }
                if error.kind == UpdateErrorKind::GenerationBusy {
                    if timing.manual {
                        anyhow::bail!("storage_pending: {}", error.message);
                    }
                    settle_generation_busy(
                        progress,
                        task,
                        "kis",
                        Some((UpdateProvider::Kis, attempts)),
                        &error.message,
                    );
                    return Ok(TaskDisposition::Settled);
                }
                if error.kind == UpdateErrorKind::StorageUnavailable {
                    anyhow::bail!("storage_pending: {}", error.message);
                }
                let now_dt = Utc::now();
                let now = now_dt.to_rfc3339();
                let can_retry = matches!(
                    error.kind,
                    UpdateErrorKind::Transient | UpdateErrorKind::Deterministic
                ) && attempts < kis_attempt_limit(error.kind)
                    && attempts + progress.coordinates[&id].halt.attempts < 3;
                let delay = can_retry
                    .then(|| retry_delay(timing, error.kind, attempts, error.retry_after_secs));
                let next_retry_at = delay.map(|duration| {
                    (now_dt
                        + chrono::Duration::from_std(duration)
                            .unwrap_or_else(|_| chrono::Duration::zero()))
                    .to_rfc3339()
                });
                let coord = materialize_failure(
                    progress,
                    task,
                    UpdateFailureObservation {
                        root: data_root,
                        provider: UpdateProvider::Kis,
                        attempt: attempts,
                        error: &error,
                        execution_state: UpdateExecutionState::KisRetryWait,
                        next_retry_at: next_retry_at.clone(),
                        now: &now,
                    },
                );
                if error.kind == UpdateErrorKind::Global {
                    record_alert(
                        progress,
                        &coord,
                        &task_bucket_id(progress, task),
                        &error.error_class,
                        "critical",
                        next_retry_at,
                        &error.proof_ids,
                        &now,
                    );
                    if let Some(state) = progress.coordinates.get_mut(&coord) {
                        state.execution_state = UpdateExecutionState::KisQueued;
                        state.kis_attempts = 0;
                        state.next_retry_at = None;
                        state.coverage_state = UpdateCoverageState::MissingRetryable;
                    }
                    open_provider_breaker(progress, now_dt);
                    progress.next_key = task.key.clone();
                    save_update_progress_async(data_root, progress).await?;
                    return Ok(TaskDisposition::Breaker);
                }
                save_update_progress_async(data_root, progress).await?;
                if let Some(delay) = delay {
                    if timing
                        .window
                        .is_some_and(|window| tokio::time::Instant::from_std(started).elapsed() + delay >= window)
                    {
                        record_alert(
                            progress,
                            &coord,
                            &task_bucket_id(progress, task),
                            "window_exceeded",
                            "error",
                            next_retry_at,
                            &error.proof_ids,
                            &now,
                        );
                        progress.stopped_because = "window_exceeded".to_string();
                        progress.retry_pending = true;
                        progress.next_key = task.key.clone();
                        save_update_progress_async(data_root, progress).await?;
                        return Ok(TaskDisposition::WindowDeferred);
                    }
                    if parallel_update::in_worker() {
                        // The persisted KisRetryWait + next_retry_at is the whole
                        // state; release the coordinate and slot for the wait.
                        return Ok(TaskDisposition::RetryWait);
                    }
                    tokio::select! {
                        _ = collection_gate::wait_for_shutdown(data_root) => return Ok(TaskDisposition::WindowDeferred),
                        _ = tokio::time::sleep(delay) => {}
                    }
                    continue;
                }
                if error.kind == UpdateErrorKind::Transient {
                    record_alert(
                        progress,
                        &coord,
                        &task_bucket_id(progress, task),
                        &error.error_class,
                        "error",
                        next_retry_at,
                        &error.proof_ids,
                        &now,
                    );
                    if let Some(state) = progress.coordinates.get_mut(&coord) {
                        state.next_retry_at = None;
                    }
                    settle_task(
                        progress,
                        task,
                        UpdateCoverageState::MissingRetryable,
                        "kis",
                        &error.proof_ids,
                        &now,
                    );
                    progress.retry_pending = true;
                    save_update_progress_async(data_root, progress).await?;
                    return Ok(TaskDisposition::Settled);
                }
                record_alert(
                    progress,
                    &coord,
                    &task_bucket_id(progress, task),
                    &error.error_class,
                    "error",
                    None,
                    &error.proof_ids,
                    &now,
                );
                settle_task(
                    progress,
                    task,
                    UpdateCoverageState::MissingTerminal,
                    "kis",
                    &error.proof_ids,
                    &now,
                );
                *progress
                    .fallback_counts
                    .entry("kis_failed".to_string())
                    .or_default() += 1;
                return Ok(TaskDisposition::Settled);
            }
        }
    }
}

/// Locate a persisted next task. If that exact key disappeared from a refreshed
/// master, continue at its sorted insertion point instead of rewinding the whole
/// run or skipping later tasks.
fn update_resume_index(tasks: &[UpdateTask], next_key: &str) -> usize {
    if next_key.is_empty() {
        return tasks.len();
    }
    if let Some(index) = tasks.iter().position(|task| task.key == next_key) {
        return index;
    }
    let next_rank = update_period_rank(next_key.rsplit(':').next().unwrap_or(""));
    tasks
        .iter()
        .position(|task| {
            let rank = update_period_rank(&task.period);
            rank > next_rank || (rank == next_rank && task.key.as_str() >= next_key)
        })
        .unwrap_or(tasks.len())
}

/// D544: only a `Decision::NotExpected { proof }` D verdict is a confirmed or
/// rule closed day. Wait/forming/due verdicts are never treated as closed.
fn confirmed_closed_day_proof(
    plan: &crate::candle_due::BoundaryPlan,
) -> Option<&crate::candle_expectations::CalendarEvidence> {
    match plan.decisions.get("D") {
        Some(crate::candle_due::Decision::NotExpected { proof }) => Some(proof),
        _ => None,
    }
}

/// Record the per-venue scheduled skip fact and return true when D/1m for this
/// venue must be omitted from the frozen plan.
fn record_scheduled_closed_day_skip(
    progress: &mut UpdateProgress,
    venue: &str,
    date: &str,
    periods: &[String],
    plan: &crate::candle_due::BoundaryPlan,
) -> bool {
    let Some(proof) = confirmed_closed_day_proof(plan) else {
        return false;
    };
    let skipped_periods: Vec<String> = periods
        .iter()
        .filter(|period| is_daily_family(period))
        .cloned()
        .collect();
    if skipped_periods.is_empty() {
        return false;
    }
    let venue = normalize_venue(venue).to_string();
    progress.skipped_closed_days.retain(|skip| {
        !(skip.venue == venue
            && skip.date == date
            && skip.reason == SCHEDULED_CONFIRMED_CLOSED_DAY_REASON)
    });
    progress.skipped_closed_days.push(ClosedDaySkip {
        venue,
        date: date.to_string(),
        periods: skipped_periods,
        reason: SCHEDULED_CONFIRMED_CLOSED_DAY_REASON.to_string(),
        proof: ClosedDayProof::from_evidence(proof),
    });
    true
}

fn all_requested_daily_periods_skipped_closed(
    progress: &UpdateProgress,
    venues: &[String],
    periods: &[String],
) -> bool {
    let requested_daily: Vec<&String> = periods
        .iter()
        .filter(|period| is_daily_family(period))
        .collect();
    if requested_daily.is_empty() || venues.is_empty() {
        return false;
    }
    venues.iter().all(|venue| {
        let venue = normalize_venue(venue);
        requested_daily.iter().all(|period| {
            progress.skipped_closed_days.iter().any(|skip| {
                normalize_venue(&skip.venue) == venue
                    && skip.date == progress.target_date
                    && skip.reason == SCHEDULED_CONFIRMED_CLOSED_DAY_REASON
                    && skip.periods.contains(period)
            })
        })
    })
}

/// D544: a zero-task closed-day skip still carries a valid empty campaign
/// manifest and denominator so merge/consumers treat it as a real checkpoint.
fn prepare_empty_closed_day_manifest(
    data_root: &str,
    progress: &mut UpdateProgress,
    now: chrono::DateTime<Utc>,
) -> Result<bool> {
    if progress.denominator.is_some() && !progress.frozen_work_ref.is_empty() {
        return Ok(true);
    }
    match crate::candle_due::listing_validity_hash(data_root, "kr") {
        Ok(listing_validity_hash) => {
            let mut empty_tasks = Vec::new();
            progress.denominator = Some(crate::candle_due::Denominator {
                frozen_at: now.to_rfc3339(),
                universe_hash: progress.universe_proof_id.clone(),
                roster_hashes: progress.roster_proof_ids.clone(),
                listing_validity_hash,
                coordinates_hash: ordered_coordinates_hash(&mut empty_tasks)?,
                coordinates_count: 0,
            });
            progress.frozen_work_ref =
                crate::candle_due::freeze_work(data_root, &empty_tasks)?;
            progress.coordinate_checkpoint = true;
            Ok(true)
        }
        Err(error) => {
            apply_scope_block(
                progress,
                PlannedScopeBlock {
                    scope: "universe:listing_validity".into(),
                    reason: format!("listing_validity_unavailable:{error}"),
                    proof_ids: vec![],
                },
                "error",
                &now.to_rfc3339(),
            );
            Ok(false)
        }
    }
}

fn settle_scheduled_closed_day_skip(
    data_root: &str,
    progress: &mut UpdateProgress,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    progress.coordinate_checkpoint = true;
    progress.running = false;
    progress.total = 0;
    progress.done = 0;
    progress.current.clear();
    progress.next_key.clear();
    progress.updated_at = now.to_rfc3339();
    progress.finished_at = Some(progress.updated_at.clone());
    progress.stopped_because = SCHEDULED_CONFIRMED_CLOSED_DAY_REASON.to_string();
    recompute_update_totals(progress);
    progress.execution_settled = true;
    progress.coverage_complete = true;
    progress.retry_pending = false;
    let updated_at = progress.updated_at.clone();
    record_summary_alert(progress, &updated_at);
    save_update_progress(data_root, progress)
}

/// CAL-0c F01: update `daily_coverage` from a campaign whose every planned
/// coordinate reached an execution terminal state.
fn record_daily_coverage(progress: &mut UpdateProgress, tasks: &[UpdateTask]) {
    let mut planned: BTreeMap<String, Vec<&UpdateTask>> = BTreeMap::new();
    for task in tasks.iter().filter(|task| is_daily_family(&task.period)) {
        planned
            .entry(format!("{}:{}", task.venue, task.period))
            .or_default()
            .push(task);
    }
    for (key, group) in planned {
        let venue = &group[0].venue;
        let Some(target) = progress
            .daily_targets
            .get(venue)
            .filter(|t| !t.date.is_empty())
            .cloned()
        else {
            continue;
        };
        // Store evidence was already applied at settle time (수리 3): a
        // coordinate is covered unless its coverage is incomplete, including
        // `target_date_missing`; clean coordinates are complete and stored.
        let missing: BTreeSet<String> = group
            .iter()
            .filter(|task| {
                progress
                    .coordinates
                    .get(&coordinate_id(progress, task))
                    .is_some_and(|state| !state.coverage_state.is_complete())
            })
            .map(|task| task.code.clone())
            .collect();
        let generation_busy: BTreeSet<String> = group
            .iter()
            .filter(|task| {
                progress
                    .coordinates
                    .get(&coordinate_id(progress, task))
                    .is_some_and(|state| state.last_error_class == "generation_busy")
            })
            .map(|task| task.code.clone())
            .collect();
        let roster = progress
            .roster_proof_ids
            .get(venue)
            .cloned()
            .unwrap_or_default();
        let previous = progress
            .daily_coverage
            .get(&key)
            .filter(|entry| {
                entry.date == target.date
                    && entry.universe_proof_id == progress.universe_proof_id
                    && entry.roster_proof_id == roster
            })
            .cloned();
        let planned_codes: BTreeSet<&str> = group.iter().map(|t| t.code.as_str()).collect();
        let mut next = DailyCoverage {
            date: target.date.clone(),
            universe_proof_id: progress.universe_proof_id.clone(),
            roster_proof_id: roster,
            ..DailyCoverage::default()
        };
        if let Some(previous) = &previous {
            // Only symbols not planned this time keep their previous standing;
            // a planned symbol is re-judged below from this campaign's result,
            // so a proven store row clears it from pending, misses and
            // exhausted alike (수리 4).
            for code in previous
                .pending
                .iter()
                .chain(&previous.exhausted)
                .filter(|c| !planned_codes.contains(c.as_str()))
            {
                if previous.exhausted.contains(code) {
                    next.exhausted.insert(code.clone());
                } else {
                    next.pending.insert(code.clone());
                }
                if let Some(count) = previous.misses.get(code) {
                    next.misses.insert(code.clone(), *count);
                }
            }
        }
        for code in &missing {
            // Ledger contention did not establish a provider target miss. Keep
            // this symbol in catch-up without spending its previous miss budget.
            if generation_busy.contains(code) {
                next.pending.insert(code.clone());
                if let Some(count) = previous.as_ref().and_then(|p| p.misses.get(code)) {
                    next.misses.insert(code.clone(), *count);
                }
                continue;
            }
            let count = previous
                .as_ref()
                .and_then(|p| p.misses.get(code))
                .copied()
                .unwrap_or(0)
                + 1;
            next.misses.insert(code.clone(), count);
            if count >= DAILY_TARGET_MAX_MISSES {
                next.exhausted.insert(code.clone());
                // 포기됨: `missing_terminal` + `retry_exhausted` — terminal, never
                // complete, distinct from the retryable `missing_retryable`.
                if let Some(task) = group.iter().find(|task| &task.code == code) {
                    let id = coordinate_id(progress, task);
                    if let Some(state) = progress.coordinates.get_mut(&id) {
                        let from = state.coverage_state;
                        state.coverage_state = UpdateCoverageState::MissingTerminal;
                        state.last_error_class = "retry_exhausted".into();
                        state.next_retry_at = None;
                        let bucket_id = state.bucket_id.clone();
                        let proofs = state.proof_ids.clone();
                        transition_coverage(progress, from, UpdateCoverageState::MissingTerminal);
                        let now = Utc::now().to_rfc3339();
                        record_alert(
                            progress,
                            &id,
                            &bucket_id,
                            "retry_exhausted",
                            "error",
                            None,
                            &proofs,
                            &now,
                        );
                    }
                }
            } else {
                next.pending.insert(code.clone());
            }
        }
        let newer = progress
            .daily_coverage
            .get(&key)
            .is_none_or(|entry| entry.date.as_str() <= target.date.as_str());
        if newer {
            progress.daily_coverage.insert(key, next);
        }
    }
}

#[cfg(test)]
async fn run_update_with_executor<E: UpdateExecutor>(
    data_root: &str,
    requested_venues: Vec<String>,
    requested_periods: Vec<String>,
    requested_throttle_ms: u64,
    now: chrono::DateTime<Utc>,
    timing: UpdateTiming,
    executor: &mut E,
) -> Result<UpdateProgress> {
    let mut admitted = false;
    run_update_admitted(
        data_root,
        requested_venues,
        requested_periods,
        requested_throttle_ms,
        now,
        timing,
        executor,
        &mut admitted,
        None,
    )
    .await
}

/// BT #68: extend the same-day campaign with the venues it does not cover yet.
/// Existing coordinates, failures, alerts and plans stay byte-identical; only the
/// added venues are planned, then the frozen work list and its denominator are
/// recomputed over the union so producer (`_update.json`) and consumers share one
/// definition of the day's expected coordinates.
fn merge_same_day_venues(
    data_root: &str,
    progress: &mut UpdateProgress,
    added_venues: &[String],
    periods: &[String],
    now: chrono::DateTime<Utc>,
    scheduled_closed_day_skip: bool,
) -> Result<()> {
    let kst = crate::util::kst_offset();
    let loaded = load_target_symbols(data_root)
        .context("same-day venue merge: collection targets unavailable")?;
    let date = NaiveDate::parse_from_str(&progress.target_date, "%Y-%m-%d")?;
    let target_date = progress.target_date.clone();
    let mut plan = update_tasks_at(
        data_root,
        &loaded.symbols,
        added_venues,
        periods,
        now.with_timezone(&kst).date_naive(),
    );
    plan.tasks
        .retain(|task| kr_minute_leg_admitted(data_root, &task.venue, &task.code, &task.period));
    progress
        .roster_proof_ids
        .extend(std::mem::take(&mut plan.roster_proof_ids));
    for block in plan.scope_blocks {
        tracing::error!("candle daily update {} blocked: {}", block.scope, block.reason);
        apply_scope_block(progress, block, "error", &now.to_rfc3339());
    }
    let mut skipped_venues = HashSet::new();
    for venue in added_venues {
        let mut boundary = crate::candle_due::BoundaryPlan::load(
            data_root, update_session(venue), normalize_venue(venue), date, now,
        );
        boundary.decisions.retain(|tf, _| {
            periods.iter().any(|p| p == tf || (tf == "D" && minute_ncnt(p).is_some()))
        });
        if scheduled_closed_day_skip
            && record_scheduled_closed_day_skip(
                progress, venue, &target_date, periods, &boundary,
            )
        {
            skipped_venues.insert(normalize_venue(venue).to_string());
        }
        progress.daily_targets.insert(normalize_venue(venue).into(), DailyTarget {
            date: progress.target_date.clone(),
            today: boundary.decisions.get("D").map(decision_kind).unwrap_or_default().into(),
            ..Default::default()
        });
        progress.boundary_plans.insert(normalize_venue(venue).into(), boundary);
    }
    if !skipped_venues.is_empty() {
        plan.tasks.retain(|task| {
            !(is_daily_family(&task.period) && skipped_venues.contains(&task.venue))
        });
    }
    if let Err(error) = period_completion::plan(data_root, &mut plan.tasks, date, now) {
        for venue in added_venues {
            for period in periods.iter().filter(|p| matches!(p.as_str(), "W" | "M" | "Y")) {
                apply_scope_block(
                    progress,
                    PlannedScopeBlock {
                        scope: format!("period:{venue}:{period}"),
                        reason: format!("period_plan_unavailable:{error}"),
                        proof_ids: vec![],
                    },
                    "error",
                    &now.to_rfc3339(),
                );
            }
        }
        plan.tasks.retain(|t| !matches!(t.period.as_str(), "W" | "M" | "Y"));
    }
    plan.tasks
        .retain(|task| !matches!(task.period.as_str(), "W" | "M" | "Y") || task.catch_up.is_some());
    let mut all: Vec<UpdateTask> = crate::candle_due::thaw_work(data_root, &progress.frozen_work_ref)?;
    let known: HashSet<String> = all.iter().map(|task| task.key.clone()).collect();
    all.extend(plan.tasks.into_iter().filter(|task| !known.contains(&task.key)));
    // Keep already-settled coordinates in the settled prefix so `done` does not
    // shrink after the merged manifest is re-sorted; unsettled legs keep the
    // D/1m-before-W/M/Y priority order.
    let settled: HashSet<(String, String, String)> = progress
        .coordinates
        .values()
        .filter(|state| state.execution_state == UpdateExecutionState::Settled)
        .map(|state| (state.venue.clone(), state.symbol.clone(), state.timeframe.clone()))
        .collect();
    all.sort_by_key(|task| {
        (
            u8::from(!settled.contains(&(task.venue.clone(), task.code.clone(), task.period.clone()))),
            update_period_rank(&task.period),
            update_venue_rank(&task.period, &task.venue),
            task.key.clone(),
        )
    });
    let coordinates_hash = crate::calendar_contract::hash(&serde_json::to_vec(&all)?);
    let frozen = crate::candle_due::freeze_work(data_root, &all)?;
    anyhow::ensure!(
        frozen == coordinates_hash,
        "same-day merge manifest hash mismatch"
    );
    let denominator = progress
        .denominator
        .as_mut()
        .context("same-day venue merge without a denominator")?;
    denominator.roster_hashes = progress.roster_proof_ids.clone();
    denominator.coordinates_hash = coordinates_hash;
    denominator.coordinates_count = all.len();
    progress.frozen_work_ref = frozen;
    progress.frozen_tasks = all;
    Ok(())
}

pub(crate) fn basis_marker_key(venue: &str, symbol: &str, timeframe: &str) -> String {
    format!("{}:{}:{}", normalize_venue(venue), symbol, timeframe)
}

fn active_basis_state(state: &UpdateCoordinateState) -> bool {
    state.basis_change.is_some()
        || matches!(
            state.last_error_class.as_str(),
            "basis_mismatch" | "period_reset_receiving"
        )
}

fn carried_basis_markers(previous: &UpdateProgress) -> BTreeMap<String, UpdateCoordinateState> {
    let mut markers: BTreeMap<String, UpdateCoordinateState> = previous
        .basis_markers
        .iter()
        .filter(|(_, state)| active_basis_state(state))
        .map(|(key, state)| (key.clone(), state.clone()))
        .collect();
    for state in previous.coordinates.values().filter(|state| active_basis_state(state)) {
        let mut carried = state.clone();
        carried.kis_pages = None;
        markers.insert(
            basis_marker_key(&state.venue, &state.symbol, &state.timeframe),
            carried,
        );
    }
    markers
}

pub(crate) fn clear_basis_marker_map(
    markers: &mut BTreeMap<String, UpdateCoordinateState>,
    venue: &str,
    symbol: &str,
    timeframe: &str,
) -> bool {
    let before = markers.len();
    markers.retain(|_, state| {
        !(state.venue.eq_ignore_ascii_case(venue)
            && state.symbol == symbol
            && state.timeframe == timeframe)
    });
    markers.len() != before
}

pub(crate) fn clear_basis_markers_for(
    progress: &mut UpdateProgress,
    venue: &str,
    symbol: &str,
    timeframe: &str,
) -> bool {
    clear_basis_marker_map(&mut progress.basis_markers, venue, symbol, timeframe)
}

/// BT #160: clear a backfill basis hold at admin reimport completion. Uses the
/// existing update-side marker map cleanup and the existing _progress.json
/// persistence path.
pub(crate) fn clear_backfill_basis_marker(
    root: &str,
    venue: &str,
    symbol: &str,
    timeframe: &str,
) -> Result<bool> {
    // Record the release before touching disk so a concurrently running
    // backfill's stale in-memory flush cannot resurrect the hold. Parse/read
    // problems are logged and never fail period_reset/KIS reception.
    BACKFILL_BASIS_RELEASED
        .lock()
        .unwrap()
        .insert(backfill_release_key(root, venue, symbol, timeframe));
    let path = progress_path(root);
    match path.try_exists() {
        Ok(false) => return Ok(false),
        Ok(true) => {}
        Err(error) => {
            tracing::warn!(%error, "backfill basis hold release status unreadable; the next backfill run re-evaluates the hold");
            return Ok(false);
        }
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, "backfill basis hold release read failed; the next backfill run re-evaluates the hold");
            return Ok(false);
        }
    };
    let mut progress: BackfillProgress = match serde_json::from_slice(&bytes) {
        Ok(progress) => progress,
        Err(error) => {
            tracing::warn!(%error, "backfill basis hold release parse failed; the next backfill run re-evaluates the hold");
            return Ok(false);
        }
    };
    if !clear_basis_marker_map(&mut progress.basis_markers, venue, symbol, timeframe) {
        return Ok(false);
    }
    if let Err(error) =
        crate::backfill_util::write_atomic(&path, &serde_json::to_string(&progress)?)
    {
        tracing::warn!(%error, "backfill basis hold release write failed; the next backfill run re-evaluates the hold");
        return Ok(false);
    }
    *PROGRESS.lock().unwrap() = None;
    Ok(true)
}

/// `admitted` turns true only once collector and ledger admission both passed.
#[allow(clippy::too_many_arguments)]
async fn run_update_admitted<E: UpdateExecutor>(
    data_root: &str,
    requested_venues: Vec<String>,
    requested_periods: Vec<String>,
    requested_throttle_ms: u64,
    now: chrono::DateTime<Utc>,
    timing: UpdateTiming,
    executor: &mut E,
    admitted: &mut bool,
    scheduled_fire_date: Option<NaiveDate>,
) -> Result<UpdateProgress> {
    run_update_admitted_with_origin(
        data_root,
        requested_venues,
        requested_periods,
        requested_throttle_ms,
        now,
        timing,
        executor,
        admitted,
        scheduled_fire_date,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_update_admitted_with_origin<E: UpdateExecutor>(
    data_root: &str,
    requested_venues: Vec<String>,
    requested_periods: Vec<String>,
    requested_throttle_ms: u64,
    now: chrono::DateTime<Utc>,
    timing: UpdateTiming,
    executor: &mut E,
    admitted: &mut bool,
    scheduled_fire_date: Option<NaiveDate>,
    breaker_auto_retry: bool,
) -> Result<UpdateProgress> {
    let _maintenance_writer = match collection_gate::collector(data_root) {
        Ok(writer) => writer,
        Err(error) => {
            crate::backfill_util::record_memory_startup_error(
                data_root,
                crate::backfill_util::StartupTask::KrUpdate,
                &format!("collector: {error:#}"),
            );
            return Err(error.into());
        }
    };
    let _ledger_permit = match runtime_write_after_contention(data_root).await {
        Ok(permit) => permit,
        Err(error) if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy => {
            // No coordinate has been selected or modified. Keep an interrupted
            // campaign's checkpoint as-is so the next trigger can resume it.
            crate::backfill_util::record_memory_startup_error(
                data_root,
                crate::backfill_util::StartupTask::KrUpdate,
                &format!("runtime_write: {error:#}"),
            );
            tracing::warn!("candle daily update admission deferred: {error}");
            return Ok(current_update_progress(data_root));
        }
        Err(error) => {
            crate::backfill_util::record_memory_startup_error(
                data_root,
                crate::backfill_util::StartupTask::KrUpdate,
                &format!("runtime_write: {error:#}"),
            );
            return Err(error.into());
        }
    };
    *admitted = true;
    crate::backfill_util::clear_memory_startup_error(
        data_root,
        crate::backfill_util::StartupTask::KrUpdate,
    );
    let previous = parallel_update::load(data_root)?;
    let previous_daily_coverage = previous.daily_coverage.clone();
    let previous_period_exhausted = previous.period_exhausted.clone();
    let previous_basis_markers = carried_basis_markers(&previous);
    let kst = crate::util::kst_offset();
    let today = now.with_timezone(&kst).format("%Y-%m-%d").to_string();
    let fire_target = scheduled_fire_date
        .map(|fire| fire.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| today.clone());
    // Only a process-interrupted running campaign resumes. A settled campaign with
    // coverage gaps starts a fresh campaign so one bad key never pins the universe.
    // A drained fire also survives midnight until its next scheduled fire.
    // Keep its frozen target, membership and provider attempt journal. Other stops (window_exceeded,
    // provider_breaker, ...) keep starting fresh.
    let policy_resume = previous.venues == requested_venues && previous.target_date == fire_target
        && previous.coordinates.values().any(|state| state.minute_policy_execution.is_some()
            && kr_minute_leg_admitted(data_root, &state.venue, &state.symbol, &state.timeframe));
    // BT #131: a scheduled fire never resumes a crashed campaign of an older
    // target date; its next fire time passed, so the fire's own campaign takes
    // over (checkpoint data is preserved below like any non-resuming start).
    let stale_running = scheduled_fire_date.is_some_and(|fire| {
        previous.running && parse_target_date(&previous.target_date).is_some_and(|target| target < fire)
    });
    let previous_superseded = previous.stopped_because.starts_with("superseded");
    let superseded_record = crate::backfill_util::TakeoverRecord {
        superseded_campaign_id: previous.campaign_id.clone(),
        superseded_target_date: previous.target_date.clone(),
        by_venue: requested_venues.join(","),
        fire_date: scheduled_fire_date.map(|d| d.to_string()).unwrap_or_default(),
        requested_at: now.to_rfc3339(),
        completed_at: Some(now.to_rfc3339()),
    };
    let breaker_resume = previous.stopped_because == "provider_breaker"
        && previous.retry_pending
        && previous.target_date == fire_target
        && requested_venues
            .iter()
            .all(|venue| previous.venues.contains(venue));
    let resuming = !stale_running && previous.running || policy_resume
        || (previous.stopped_because == "collectors_paused"
            && (previous.target_date == today
                || previous.venues.iter().all(|venue| {
                    parse_target_date(&previous.target_date) == Some(latest_scheduled_fire(
                        now.with_timezone(&kst).naive_local(),
                        parse_hhmm(&venue_update_time(venue)),
                    ))
                }))
            && requested_venues.iter().all(|venue| previous.venues.contains(venue)))
        || breaker_resume
        // BT #68: a run that checkpointed a same-day merge yield resumes its
        // settled prefix when its own venue fires again before the merge.
        || (previous.stopped_because == SAME_DAY_MERGE_YIELD_REASON
            && previous.target_date == fire_target
            && requested_venues.iter().all(|venue| previous.venues.contains(venue)));
    // BT #68: a later venue's fire on the SAME trading day (KRX 20:10, then NXT
    // 20:30) must extend the day's campaign instead of replacing it. Replacing it
    // discarded the first venue's coordinates, failures and alerts from
    // `_update.json`, which every consumer reads as the day's single campaign.
    let added_venues: Vec<String> = requested_venues
        .iter()
        .filter(|venue| !previous.venues.contains(venue))
        .cloned()
        .collect();
    let same_day_merge = !resuming
        && previous.coordinate_checkpoint
        && previous.target_date == fire_target
        && !previous.campaign_id.is_empty()
        && previous.denominator.is_some()
        && !previous.frozen_work_ref.is_empty()
        && !previous.venues.is_empty()
        && !added_venues.is_empty()
        && requested_periods.iter().all(|period| previous.periods.contains(period));
    let requested_venue_primary = requested_venues.first().cloned().unwrap_or_default();
    let venues = if resuming && !previous.venues.is_empty() {
        previous.venues.clone()
    } else if same_day_merge {
        let mut merged = previous.venues.clone();
        merged.extend(added_venues.iter().cloned());
        merged.sort();
        merged.dedup();
        merged
    } else {
        requested_venues
    };
    let periods = if (resuming || same_day_merge) && !previous.periods.is_empty() {
        previous.periods.clone()
    } else {
        requested_periods
    };
    let throttle_ms = if resuming && previous.throttle_ms > 0 {
        previous.throttle_ms
    } else {
        requested_throttle_ms
    };
    let target_date = if (resuming || same_day_merge) && !previous.target_date.is_empty() {
        previous.target_date.clone()
    } else {
        // A scheduled catch-up (e.g. boot at 04:20 KST for the previous 20:10
        // fire) belongs to its fire date, not to the wall-clock day that has not
        // reached its settlement boundary yet.
        fire_target
    };
    if !resuming && !same_day_merge {
        preserve_retired_kr_minutes(data_root, &previous)?;
    }
    let mut progress = if resuming || same_day_merge {
        previous
    } else {
        UpdateProgress::default()
    };
    if !resuming && !same_day_merge {
        progress.daily_coverage = previous_daily_coverage;
        progress.period_exhausted = previous_period_exhausted;
        progress.basis_markers = previous_basis_markers;
        progress.breaker_retry_count = 0;
        progress.breaker_next_retry_at = None;
        progress.requeued_provisional_count = 0;
        progress.scheduled_fire = scheduled_fire_date
            .filter(|_| !breaker_auto_retry)
            .map(|fire_date| ScheduledFireOrigin {
                venue: normalize_venue(&requested_venue_primary).to_string(),
                fire_date: fire_date.format("%Y-%m-%d").to_string(),
            });
        progress.campaign_id = format!("kr-equity-{}-{}", target_date, now.timestamp_millis());
        progress.started_at = now.to_rfc3339();
        progress.errors = 0;
    }
    if scheduled_fire_date.is_some() && !resuming && !same_day_merge {
        if stale_running {
            crate::backfill_util::record_completed_takeover(UPDATE_LANE, data_root, superseded_record);
        } else if previous_superseded {
            crate::backfill_util::complete_takeover(UPDATE_LANE, data_root, &now.to_rfc3339());
        }
    }
    progress.running = true;
    progress.execution_settled = false;
    progress.coverage_complete = false;
    progress.retry_pending = false;
    progress.breaker_next_retry_at = None;
    progress.stopped_because.clear();
    progress.calendar_wait.clear();
    progress.scope_blocks.retain(|_, block| !block.reason.starts_with("boundary_wait_calendar"));
    progress.target_date = target_date;
    progress.current.clear();
    progress.periods = periods.clone();
    // BT #158 r5: a scheduled fire that takes over or merges into an
    // un-attributed campaign claims it as this fire's campaign only when the
    // campaign already covers the full scheduled periods. A narrower manual
    // campaign (e.g. D-only) stays un-attributed so the scheduled fire still
    // runs separately. Breaker timer auto-resume is not a scheduled fire.
    if (resuming || same_day_merge)
        && !breaker_auto_retry
        && progress.scheduled_fire.is_none()
    {
        if let Some(fire_date) = scheduled_fire_date {
            let scheduled = scheduled_periods();
            let fire_date_text = fire_date.format("%Y-%m-%d").to_string();
            if scheduled.iter().all(|period| periods.contains(period))
                && progress.target_date == fire_date_text
                && venues
                    .iter()
                    .any(|v| normalize_venue(v) == normalize_venue(&requested_venue_primary))
            {
                progress.scheduled_fire = Some(ScheduledFireOrigin {
                    venue: normalize_venue(&requested_venue_primary).to_string(),
                    fire_date: fire_date_text,
                });
            }
        }
    }
    progress.venues = venues.clone();
    progress.throttle_ms = throttle_ms;
    progress.updated_at = now.to_rfc3339();
    progress.finished_at = None;
    if !resuming && !same_day_merge {
        progress.scope_blocks.clear();
        progress.alerts.clear();
        progress.summary_alert = None;
        progress.coordinates.clear();
        progress.failures.clear();
        progress.execution_counts.clear();
        progress.coverage_counts.clear();
        progress.fallback_counts.clear();
        progress.roster_proof_ids.clear();
        progress.universe_proof_id.clear();
        progress.daily_targets.clear();
    }

    // BT #131: register this run so a later fire can ask it to yield; dropping the
    // lease (any return path) wakes the scheduler waiting for the update gate.
    let _lease = crate::backfill_util::UpdateRunLease::acquire(
        UPDATE_LANE,
        data_root,
        &progress.campaign_id,
        parse_target_date(&progress.target_date),
        &venues,
        None,
    );
    // D544: only scheduled automatic campaigns (not resumes, manual runs or
    // backfill) may skip D/1m for a venue whose D BoundaryPlan is NotExpected.
    let scheduled_closed_day_skip = scheduled_fire_date.is_some()
        && scheduled_fire_date == parse_target_date(&progress.target_date)
        && !resuming;
    // New campaigns freeze the actual due task set before the first provider call.
    // Legacy interrupted checkpoints acquire their first snapshot here.
    if (!resuming && !same_day_merge) || progress.denominator.is_none() {
        let loaded = match load_target_symbols(data_root) {
            Ok(loaded) => loaded,
            Err(error) => {
                let message: String = format!("{error:#}").chars().take(512).collect();
                let proof_id = crate::util::sha256_hex(message.as_bytes());
                apply_scope_block(
                    &mut progress,
                    PlannedScopeBlock {
                        scope: "universe:kr".to_string(),
                        reason: "universe_unavailable".to_string(),
                        proof_ids: vec![proof_id],
                    },
                    "critical",
                    &now.to_rfc3339(),
                );
                progress.running = false;
                progress.execution_settled = false;
                progress.coverage_complete = false;
                progress.retry_pending = true;
                progress.stopped_because = "scope_blocked(universe_unavailable)".to_string();
                crate::backfill_util::apply_startup_failure(
                    &mut progress,
                    &format!("load_target_symbols: {message}"),
                    false,
                    false,
                );
                progress.total = 0;
                progress.done = 0;
                progress.updated_at = now.to_rfc3339();
                progress.finished_at = Some(progress.updated_at.clone());
                recompute_update_totals(&mut progress);
                record_summary_alert(&mut progress, &now.to_rfc3339());
                save_update_progress(data_root, &progress)?;
                tracing::error!(
                "candle daily update blocked before provider calls: universe_unavailable: {message}"
            );
                return Ok(progress);
            }
        };
        progress.universe_proof_id = loaded.proof_id;
        if loaded.symbols.is_empty() {
            // 목록 모드에 종목이 하나도 없다 — 확인된 0 이다(모름이 아니다). 할 일이 없어
            // 재시도 대기로 남기지 않는다.
            progress.running = false;
            progress.retry_pending = false;
            progress.stopped_because = "no_collection_targets".to_string();
            progress.total = 0;
            progress.done = 0;
            progress.updated_at = now.to_rfc3339();
            progress.finished_at = Some(progress.updated_at.clone());
            save_update_progress(data_root, &progress)?;
            return Ok(progress);
        }
        let mut plan = update_tasks_at(
            data_root,
            &loaded.symbols,
            &venues,
            &periods,
            now.with_timezone(&kst).date_naive(),
        );
        plan.tasks.retain(|task| kr_minute_leg_admitted(data_root, &task.venue, &task.code, &task.period));
        progress.roster_proof_ids = std::mem::take(&mut plan.roster_proof_ids);
        for block in plan.scope_blocks {
            tracing::error!(
                "candle daily update {} blocked: {}",
                block.scope,
                block.reason
            );
            apply_scope_block(&mut progress, block, "error", &now.to_rfc3339());
        }
        progress.boundary_plans.clear();
        progress.daily_targets.clear();
        let date = NaiveDate::parse_from_str(&progress.target_date, "%Y-%m-%d")?;
        let target_date = progress.target_date.clone();
        let mut skipped_venues = HashSet::new();
        for venue in &venues {
            let mut boundary = crate::candle_due::BoundaryPlan::load(
                data_root, update_session(venue), normalize_venue(venue), date, now,
            );
            boundary.decisions.retain(|tf, _| {
                periods.iter().any(|p| p == tf || (tf == "D" && minute_ncnt(p).is_some()))
            });
            if scheduled_closed_day_skip
                && record_scheduled_closed_day_skip(
                    &mut progress, venue, &target_date, &periods, &boundary,
                )
            {
                skipped_venues.insert(normalize_venue(venue).to_string());
            }
            progress.daily_targets.insert(normalize_venue(venue).into(), DailyTarget {
                date: progress.target_date.clone(),
                today: boundary.decisions.get("D").map(decision_kind).unwrap_or_default().into(),
                ..Default::default()
            });
            progress.boundary_plans.insert(normalize_venue(venue).into(), boundary);
        }
        if !skipped_venues.is_empty() {
            plan.tasks.retain(|task| {
                !(is_daily_family(&task.period) && skipped_venues.contains(&task.venue))
            });
        }
        if let Err(error) = period_completion::plan(data_root, &mut plan.tasks, date, now) {
            for venue in &venues {
                for period in periods
                    .iter()
                    .filter(|p| matches!(p.as_str(), "W" | "M" | "Y"))
                {
                    apply_scope_block(
                        &mut progress,
                        PlannedScopeBlock {
                            scope: format!("period:{venue}:{period}"),
                            reason: format!("period_plan_unavailable:{error}"),
                            proof_ids: vec![],
                        },
                        "error",
                        &now.to_rfc3339(),
                    );
                }
            }
            plan.tasks
                .retain(|t| !matches!(t.period.as_str(), "W" | "M" | "Y"));
        }
        plan.tasks.retain(|task| {
            !matches!(task.period.as_str(), "W" | "M" | "Y") || task.catch_up.is_some()
        });
        if !plan.tasks.is_empty() {
            match crate::candle_due::listing_validity_hash(data_root, "kr") {
                Ok(listing_validity_hash) => {
                    progress.denominator = Some(crate::candle_due::Denominator {
                        frozen_at: now.to_rfc3339(),
                        universe_hash: progress.universe_proof_id.clone(),
                        roster_hashes: progress.roster_proof_ids.clone(),
                        listing_validity_hash,
                        coordinates_hash: ordered_coordinates_hash(&mut plan.tasks)?,
                        coordinates_count: plan.tasks.len(),
                    });
                }
                Err(error) => {
                    apply_scope_block(
                        &mut progress,
                        PlannedScopeBlock {
                            scope: "universe:listing_validity".into(),
                            reason: format!("listing_validity_unavailable:{error}"),
                            proof_ids: vec![],
                        },
                        "error",
                        &now.to_rfc3339(),
                    );
                    plan.tasks.clear();
                }
            }
        }
        progress.frozen_tasks = plan.tasks;
        if progress.frozen_tasks.is_empty() {
            if progress.scope_blocks.is_empty()
                && all_requested_daily_periods_skipped_closed(&progress, &venues, &periods)
                && prepare_empty_closed_day_manifest(data_root, &mut progress, now)?
            {
                settle_scheduled_closed_day_skip(data_root, &mut progress, now)?;
                return Ok(progress);
            }
            if progress
                .boundary_plans
                .values()
                .all(|p| p.decisions.is_empty())
                && progress.scope_blocks.is_empty()
            {
                let proof = progress.universe_proof_id.clone();
                apply_scope_block(
                    &mut progress,
                    PlannedScopeBlock {
                        scope: "campaign:expected".into(),
                        reason: "expected_tasks_unproved".into(),
                        proof_ids: vec![proof],
                    },
                    "critical",
                    &now.to_rfc3339(),
                );
            }
            progress.running = false;
            progress.total = 0;
            progress.done = 0;
            progress.stopped_because = if !progress.scope_blocks.is_empty() {
                "scope_blocked"
            } else {
                "boundary_not_due"
            }.into();
            progress.retry_pending = true;
            recompute_update_totals(&mut progress);
            record_summary_alert(&mut progress, &now.to_rfc3339());
            progress.finished_at = Some(now.to_rfc3339());
            save_update_progress(data_root, &progress)?;
            return Ok(progress);
        }
    }
    if same_day_merge {
        merge_same_day_venues(
            data_root,
            &mut progress,
            &added_venues,
            &periods,
            now,
            scheduled_closed_day_skip,
        )?;
    }
    if (resuming || same_day_merge) && !progress.frozen_work_ref.is_empty() {
        progress.frozen_tasks = crate::candle_due::thaw_work(data_root, &progress.frozen_work_ref)?;
    } else {
        progress.frozen_work_ref =
            crate::candle_due::freeze_work(data_root, &progress.frozen_tasks)?;
    }
    let tasks = progress.frozen_tasks.clone();
    requeue_provisional_settled_coords(
        data_root,
        &mut progress,
        &tasks,
        now,
        scheduled_fire_date,
        resuming,
        same_day_merge,
    )?;
    // BT #139: settle the denominator-consistent totals BEFORE the halt refresh
    // saves an intermediate checkpoint, so an interruption there never persists
    // `denominator.coordinates_count != total` (503 inconsistent_checkpoint).
    // `total` first: `migrate` projects and recomputes the totals from it.
    progress.total = tasks.len();
    let start_index = if same_day_merge {
        // Settled coordinates keep their state; only the contiguous settled prefix
        // is skipped by the sequential path.
        parallel_update::migrate(&mut progress, &tasks, 0);
        progress.done
    } else if resuming {
        if progress.next_key.is_empty() {
            progress.done.min(tasks.len())
        } else {
            update_resume_index(&tasks, &progress.next_key)
        }
    } else {
        0
    };
    progress.done = start_index;
    progress.next_key = tasks
        .get(start_index)
        .map(|task| task.key.clone())
        .unwrap_or_default();
    recompute_update_totals(&mut progress);
    if (progress.halt.is_none()
        || halt::selection_pending(&progress)
        || progress
            .halt
            .as_ref()
            .is_some_and(|s| s.reason == "initialization_interrupted_unverified"))
        && tasks
            .iter()
            .any(|t| t.venue == "krx" && matches!(t.period.as_str(), "D" | "1m"))
    {
        halt::refresh_selection(data_root, &mut progress, executor).await?;
    }
    progress.last_error = None;
    crate::backfill_util::clear_memory_startup_error(
        data_root,
        crate::backfill_util::StartupTask::KrUpdate,
    );
    save_update_progress(data_root, &progress)?;

    if resuming {
        tracing::info!(
            "candle daily update: interrupted campaign {} resuming at {}/{} ({})",
            progress.campaign_id,
            start_index,
            tasks.len(),
            progress.next_key
        );
    }
    // Window checks and async waits share the runtime's monotonic clock. The
    // std representation preserves the existing admission/deadline interfaces.
    if policy_resume {
        for task in &tasks {
            let id = coordinate_id(&progress, task);
            if let Some(state) = progress.coordinates.get_mut(&id) {
                if state.minute_policy_execution.is_some()
                    && kr_minute_leg_admitted(data_root, &task.venue, &task.code, &task.period)
                {
                    state.execution_state = state.minute_policy_execution.take().expect("retired minute");
                }
            }
        }
        parallel_update::project(&mut progress, &tasks);
    }
    let start_index = if policy_resume { progress.done } else { start_index };
    let started = tokio::time::Instant::now().into_std();
    // A transient outage can present as coordinate-local errors. Three consecutive
    // LS-exhausted coordinates prove a provider-wide incident strongly enough to
    // stop mass KIS fallback while preserving every remaining coordinate unspent.
    let mut consecutive_ls_exhausted = 0u32;
    if executor.fork().is_some() {
        parallel_update::migrate(&mut progress, &tasks, start_index);
        save_update_progress(data_root, &progress)?;
        parallel_update::run(data_root, &mut progress, &tasks, executor, &timing, started).await?;
        if collection_gate::is_shutting_down(data_root) {
            save_update_progress(data_root, &progress)?;
            return Ok(progress);
        }
        if !progress.stopped_because.is_empty() {
            progress.running = false;
            progress.retry_pending = true;
            if is_yield_stop(&progress.stopped_because) {
                progress.execution_settled = false;
                progress.coverage_complete = false;
            }
            progress.current.clear();
            progress.updated_at = Utc::now().to_rfc3339();
            progress.finished_at = Some(progress.updated_at.clone());
            recompute_update_totals(&mut progress);
            let now = progress.updated_at.clone();
            record_summary_alert(&mut progress, &now);
            save_update_progress(data_root, &progress)?;
            return Ok(progress);
        }
    } else {
        // Retired minutes resume after D legs and before W/M/Y (or the 1m block),
        // matching the D·1m-before-W/M/Y frozen order.
        let minute_stage = tasks.partition_point(|task| update_period_rank(&task.period) == 0);
        let resume_carry = periods.iter().any(|period| period == "1m");
        let mut carry_resumed = false;
        if resume_carry && start_index >= minute_stage {
            resume_retired_kr_minutes(data_root, executor, &timing, started, &mut progress).await?;
            carry_resumed = true;
            if !progress.stopped_because.is_empty() {
                stop_update_preserving_progress(data_root, &mut progress)?;
                return Ok(progress);
            }
        }
        for (index, task) in tasks.iter().enumerate().skip(start_index) {
            if !carry_resumed && index >= minute_stage {
                resume_retired_kr_minutes(data_root, executor, &timing, started, &mut progress).await?;
                carry_resumed = true;
                if !progress.stopped_because.is_empty() {
                    stop_update_preserving_progress(data_root, &mut progress)?;
                    return Ok(progress);
                }
            }
            if collection_gate::is_shutting_down(data_root) {
                break;
            }
            if collection_gate::automatic_collection_paused(data_root) {
                progress.stopped_because = "collectors_paused".into();
                progress.retry_pending = true;
                break;
            }
            if let Some(reason) = update_yield_reason(data_root) {
                progress.stopped_because = reason.into();
                break;
            }
            progress.current = task.key.clone();
            match run_one_update_task(data_root, &mut progress, task, executor, &timing, started)
                .await?
            {
                TaskDisposition::Settled => {
                    progress.done = index + 1;
                    progress.next_key = tasks
                        .get(index + 1)
                        .map(|next| next.key.clone())
                        .unwrap_or_default();
                    progress.updated_at = Utc::now().to_rfc3339();
                    recompute_update_totals(&mut progress);
                    save_update_progress(data_root, &progress)?;
                    let coordinate = coordinate_id(&progress, task);
                    let transient_supplement =
                        progress.coordinates.get(&coordinate).is_some_and(|state| {
                            state.execution_state == UpdateExecutionState::Settled
                                && state.source == "kis"
                                && !state.coverage_state.is_complete()
                                && state.last_error_class == "provider_transient"
                        });
                    if transient_supplement {
                        consecutive_ls_exhausted = consecutive_ls_exhausted.saturating_add(1);
                    } else {
                        consecutive_ls_exhausted = 0;
                    }
                    if consecutive_ls_exhausted >= 3 && progress.done < progress.total {
                        let now_dt = Utc::now();
                        let now = now_dt.to_rfc3339();
                        let bucket_id = task_bucket_id(&progress, task);
                        let proof_ids = progress
                            .coordinates
                            .get(&coordinate)
                            .map(|state| state.proof_ids.clone())
                            .unwrap_or_default();
                        record_alert(
                            &mut progress,
                            &coordinate,
                            &bucket_id,
                            "provider_global",
                            "critical",
                            None,
                            &proof_ids,
                            &now,
                        );
                        progress.running = false;
                        open_provider_breaker(&mut progress, now_dt);
                        progress.current.clear();
                        progress.updated_at = now;
                        progress.finished_at = Some(progress.updated_at.clone());
                        recompute_update_totals(&mut progress);
                        let updated_at = progress.updated_at.clone();
                        record_summary_alert(&mut progress, &updated_at);
                        save_update_progress(data_root, &progress)?;
                        return Ok(progress);
                    }
                    if !timing.throttle.is_zero() {
                        tokio::select! {
                            _ = collection_gate::wait_for_shutdown(data_root) => break,
                            _ = tokio::time::sleep(timing.throttle) => {}
                        }
                    }
                }
                TaskDisposition::Breaker | TaskDisposition::WindowDeferred | TaskDisposition::RetryWait => {
                    if collection_gate::is_shutting_down(data_root) {
                        break;
                    }
                    progress.running = false;
                    progress.execution_settled = false;
                    progress.coverage_complete = false;
                    if is_yield_stop(&progress.stopped_because) {
                        progress.retry_pending = true;
                        progress.current.clear();
                    }
                    progress.updated_at = Utc::now().to_rfc3339();
                    progress.finished_at = Some(progress.updated_at.clone());
                    recompute_update_totals(&mut progress);
                    record_summary_alert(&mut progress, &Utc::now().to_rfc3339());
                    save_update_progress(data_root, &progress)?;
                    return Ok(progress);
                }
            }
        }
        if resume_carry && !carry_resumed && progress.stopped_because.is_empty()
            && !collection_gate::is_shutting_down(data_root)
        {
            resume_retired_kr_minutes(data_root, executor, &timing, started, &mut progress).await?;
            if !progress.stopped_because.is_empty() {
                stop_update_preserving_progress(data_root, &mut progress)?;
                return Ok(progress);
            }
        }
    }

    if collection_gate::is_shutting_down(data_root) {
        save_update_progress(data_root, &progress)?;
        return Ok(progress);
    }

    if is_yield_stop(&progress.stopped_because) {
        stop_update_preserving_progress(data_root, &mut progress)?;
        return Ok(progress);
    }

    if progress.stopped_because == "collectors_paused" {
        progress.running = false;
        progress.execution_settled = false;
        progress.coverage_complete = false;
        progress.updated_at = Utc::now().to_rfc3339();
        progress.finished_at = Some(progress.updated_at.clone());
        recompute_update_totals(&mut progress);
        save_update_progress(data_root, &progress)?;
        return Ok(progress);
    }

    if tasks.iter().any(|task| task.venue == "krx") {
        let root = data_root.to_string();
        match tokio::task::spawn_blocking(move || rebuild_corporate_event_ledger(&root, "krx"))
            .await
        {
            Ok(Ok(n)) => tracing::info!("corporate-event ledger rebuilt: {n} symbols"),
            Ok(Err(error)) => tracing::warn!("corporate-event ledger rebuild failed: {error}"),
            Err(error) => tracing::warn!("corporate-event ledger task failed: {error}"),
        }
    }
    // CAL-0c F01: record, per `venue:period`, which planned symbols reached
    // complete coverage for the D target. Only this campaign's actually
    // processed symbols are credited; incomplete ones stay pending and a later
    // catch-up of the same target reruns exactly them.
    record_daily_coverage(&mut progress, &tasks);
    period_completion::record_exhausted(data_root, &mut progress, &tasks);
    if tasks.is_empty()
        && progress.scope_blocks.is_empty()
        && all_requested_daily_periods_skipped_closed(&progress, &venues, &periods)
        && prepare_empty_closed_day_manifest(data_root, &mut progress, now)?
    {
        settle_scheduled_closed_day_skip(data_root, &mut progress, now)?;
        return Ok(progress);
    }
    progress.running = false;
    progress.retry_pending = false;
    progress.current.clear();
    progress.next_key.clear();
    progress.done = progress.total;
    progress.updated_at = Utc::now().to_rfc3339();
    progress.finished_at = Some(progress.updated_at.clone());
    recompute_update_totals(&mut progress);
    progress.retry_pending = !progress.coverage_complete;
    progress.stopped_because = if !progress.scope_blocks.is_empty() {
        "scope_blocked".to_string()
    } else if progress.coverage_complete {
        "settled_coverage_complete".to_string()
    } else {
        "settled_with_gaps".to_string()
    };
    let updated_at = progress.updated_at.clone();
    record_summary_alert(&mut progress, &updated_at);
    save_update_progress(data_root, &progress)?;
    tracing::info!(
        "candle daily update settled: {}/{} tasks, isolated={}, unresolved={}, coverage_complete={}",
        progress.done,
        progress.total,
        progress.isolated_count,
        progress.unresolved_count,
        progress.coverage_complete
    );
    Ok(progress)
}

async fn run_update(
    state: Arc<EngineState>,
    requested_venues: Vec<String>,
    requested_periods: Vec<String>,
    requested_throttle_ms: u64,
    scheduled_fire_date: Option<NaiveDate>,
) {
    let mut admitted = false;
    run_update_tracked(
        &state,
        requested_venues,
        requested_periods,
        requested_throttle_ms,
        &mut admitted,
        scheduled_fire_date,
        false,
    )
    .await;
}

async fn run_update_tracked(
    state: &Arc<EngineState>,
    requested_venues: Vec<String>,
    requested_periods: Vec<String>,
    requested_throttle_ms: u64,
    admitted: &mut bool,
    scheduled_fire_date: Option<NaiveDate>,
    breaker_auto_retry: bool,
) -> Option<UpdateProgress> {
    // 시드 백필은 이 표시가 있는 동안 레그 경계에서 양보한다(PLAN-v0.3 NB1 규칙의 국장 판).
    let _regular = crate::backfill_util::RegularUpdateMark::new("kr", &state.data_root);
    let venues_for_timing = requested_venues.clone();
    let timing = UpdateTiming::production(&venues_for_timing, requested_throttle_ms);
    let mut executor = ProductionUpdateExecutor {
        state,
        allow_rebase: true,
        max_physical_attempts: None,
    };
    match run_update_admitted_with_origin(
        &state.data_root,
        requested_venues,
        requested_periods,
        requested_throttle_ms,
        Utc::now(),
        timing,
        &mut executor,
        admitted,
        scheduled_fire_date,
        breaker_auto_retry,
    )
    .await
    {
        Ok(progress) => {
            schedule_breaker_retry_if_needed(state, &progress);
            Some(progress)
        }
        Err(error) => {
            tracing::error!(
                "candle daily update aborted because durable state could not be preserved: {error:#}"
            );
            None
        }
    }
}

/// Kick off the incremental all-symbols update in the background. Runs
/// INDEPENDENTLY of the backfill `RUNNING` lock: sharing that lock let a hung or
/// multi-week backfill starve the updater until whole venues' stores froze (the
/// 2026-07-10 krx incident). Same-file safety against a concurrent backfill
/// comes from the per-file locks inside `merge_write` (different files proceed
/// concurrently, the same file serializes), and the shared LS `pace()` gate
/// keeps the combined request rate at ≤1/sec regardless of how many crawls run.
/// Returns false when another incremental run is active. Deep backfill remains
/// independent and same-file writes still serialize in `merge_write`.
pub fn spawn_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
) -> bool {
    spawn_update_with_fire(state, venues, periods, throttle_ms, None)
}

/// BT #158: breaker auto-resume keeps the campaign's frozen fire date so the
/// same target campaign can resume even after midnight; manual runs call
/// `spawn_update` with `None` and only resume a same-day target.
fn spawn_breaker_retry_update(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    fire_date: NaiveDate,
    scheduled_fire: Option<ScheduledFireOrigin>,
) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "kr_update");
    let started = crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        let mut admitted = false;
        let result = run_update_tracked(
            &state,
            venues,
            periods,
            throttle_ms,
            &mut admitted,
            Some(fire_date),
            true,
        )
        .await;
        let Some(origin) = scheduled_fire else {
            return;
        };
        let scheduled = scheduled_periods();
        let finished = admitted
            && result.as_ref().is_some_and(|progress| {
                !progress.venues.is_empty()
                    && progress.venues.iter().all(|venue| {
                        scheduled_run_finished(admitted, Some(progress), venue, &scheduled)
                    })
            });
        if !finished {
            return;
        }
        let Some(origin_date) = parse_target_date(&origin.fire_date) else {
            return;
        };
        let Some(progress) = result.as_ref() else {
            return;
        };
        if origin.venue.is_empty() {
            for venue in &progress.venues {
                mark_scheduled_done(&state.data_root, venue, origin_date);
            }
        } else {
            mark_campaign_venues_done(&state.data_root, &origin.venue, progress, origin_date);
        }
    });
    if !started {
        tracing::warn!("candle daily update: previous incremental run is still active");
    }
    started
}

fn spawn_update_with_fire(
    state: Arc<EngineState>,
    venues: Vec<String>,
    periods: Vec<String>,
    throttle_ms: u64,
    scheduled_fire_date: Option<NaiveDate>,
) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "kr_update");
    let started = crate::backfill_util::spawn_exclusive(
        &UPDATE_RUNNING,
        run_update(
            state,
            venues,
            periods,
            throttle_ms,
            scheduled_fire_date,
        ),
    );
    if !started {
        tracing::warn!("candle daily update: previous incremental run is still active");
    }
    started
}

pub fn update_is_running() -> bool {
    <CandleProgressStore as crate::backfill_util::ProgressStore>::is_running(&UPDATE_RUNNING)
}

/// The last weekday (Mon–Fri) on/before the last calendar day of `date`'s month.
/// KRX/NXT trade Mon–Fri; weekends roll back to Friday. Holiday-agnostic — a period
/// bar is already finalized by its last calendar weekday, so fetching on that day
/// (even a holiday) returns the final W/M/Y bar.
fn last_weekday_of_month(date: NaiveDate) -> NaiveDate {
    let first_next = if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1)
    }
    .unwrap();
    let mut last = first_next - Duration::days(1);
    while matches!(last.weekday(), Weekday::Sat | Weekday::Sun) {
        last -= Duration::days(1);
    }
    last
}

/// `period`(D/W/M/Y) 버킷이 **확정되는 날**(그 버킷의 마지막 거래일).
///
/// 버킷 동일성 판정에도 그대로 쓴다 — 같은 버킷 ⟺ 같은 마지막 거래일이라,
/// 별도의 버킷 키 없이 이 한 함수로 "같은 버킷인가 / 그 버킷이 끝났는가"를 모두 답한다.
/// Legacy reader partition helper only; updater due decisions use N2.
pub fn bucket_final_trading_day(date: NaiveDate, period: &str) -> NaiveDate {
    match period.trim().to_ascii_uppercase().as_str() {
        // ISO 주(월~금)의 금요일.
        "W" => {
            let monday = date - Duration::days(date.weekday().num_days_from_monday() as i64);
            monday + Duration::days(4)
        }
        "M" => last_weekday_of_month(date),
        // 그 해 12월의 마지막 거래일.
        "Y" => NaiveDate::from_ymd_opt(date.year(), 12, 1)
            .map(last_weekday_of_month)
            .unwrap_or(date),
        // D는 그 날 자체가 버킷이다.
        _ => date,
    }
}

/// venue의 일봉 **정산 시각**(KST `(hh, mm)`). 그 시각이 지나야 그날 봉이 굳는다.
///
/// `unified`는 KRX/NXT 중 **늦은 쪽**이다 — 통합봉은 NXT 애프터마켓(~20:00)까지 끝나야
/// 그날 값이 더 이상 변하지 않는다. `venue_update_time("unified")`는 `_` 분기로 떨어져
/// KRX 시각(20:10)을 주므로 그대로 쓰면 20:10~20:30 사이 통합봉을 확정으로 오판한다.
///
/// KRX 일봉은 가격 = 정규장(15:30), 거래량 = 하루 전체(애프터마켓 16:00~20:00 포함)다
/// (2026-10-22 사용자 최종 결정). 그래서 KRX 도 [`KR_DAILY_SETTLE_FLOOR`](20:10) 전에는
/// 그날 봉(거래량)이 형성 중이다.
pub fn venue_settle_hhmm(venue: &str) -> (u32, u32) {
    let v = normalize_venue(venue);
    if v == "unified" {
        return std::cmp::max(
            parse_hhmm(&venue_update_time("krx")),
            parse_hhmm(&venue_update_time("nxt")),
        );
    }
    parse_hhmm(&venue_update_time(v))
}

/// 이 일/주/월/년봉이 **미확정(진행 중)** 인가 — 날짜가 아니라 **정산 기준**으로 판정한다.
///
/// 이전 PostgreSQL candle-cache helper는 `봉 날짜 < 오늘`이라는 순수 날짜 비교라
/// 시각 개념이 없었다. 그래서 마감 후 업데이터가 적재한 **그날의 확정봉**까지 오늘 날짜라는
/// 이유만으로 탈락시켰다 — 실측: `candle-store.bak-20260730/krx/D/000660.csv`의 mtime이
/// `7월 30 16:26`(16:10 업데이터 직후)인데 마지막 행이 ts=1785369600 = 2026-07-30 **당일**
/// 봉이다. 즉 스토어는 매 거래일 16:10부터 자정까지 오늘 확정봉을 갖고 있고, 날짜 필터는
/// 그 8시간 동안 확정 데이터를 버렸다.
///
/// 판정:
/// - 봉의 버킷 마지막 거래일 != 오늘의 버킷 마지막 거래일 → 지난 버킷 = **확정**
/// - 같은 버킷이고 그 마지막 거래일이 이미 지났으면 → **확정**(주말에 보는 금요일 주봉 등)
/// - 같은 버킷이고 마지막 거래일이 오늘이면 → venue 정산 시각 경과 여부로 판정
/// - 마지막 거래일이 아직 미래면 → **미확정**(진행 중인 주/월/연봉)
///
/// 분봉은 이 규약이 아니다(절대 시각 + 실시간 피드 경로).
pub fn is_unsettled_daily_bar(
    ts: i64,
    period: &str,
    venue: &str,
    now_kst: chrono::NaiveDateTime,
) -> bool {
    // 일봉 계열 ts 규약 = 그 날짜의 UTC 자정(ls_rest::parse_yyyymmdd / normalize_daily_ts).
    let Some(bar_date) = chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.date_naive()) else {
        return false;
    };
    let today = now_kst.date();
    let bar_final = bucket_final_trading_day(bar_date, period);
    let today_final = bucket_final_trading_day(today, period);
    if bar_final != today_final {
        return false; // 지난(또는 다른) 버킷 — 이미 확정
    }
    if bar_final < today {
        return false; // 버킷 마지막 거래일이 지났다 — 확정
    }
    if bar_final > today {
        return true; // 아직 끝나지 않은 주/월/연 버킷
    }
    // 마지막 거래일이 바로 오늘 — 정산 시각 전이면 미확정.
    let (hh, mm) = venue_settle_hhmm(venue);
    let t = now_kst.time();
    (t.hour(), t.minute()) < (hh, mm)
}

/// Candidate periods only. N2 filters each exact venue at campaign creation.
fn scheduled_periods() -> Vec<String> {
    let mut periods: Vec<String> = PERIODS.iter().map(|p| (*p).into()).collect();
    periods.extend(minute_periods());
    periods
}

/// 국장 일봉 확정·저장 하한(KST). 2026-09-14 KRX 애프터마켓(16:00~20:00) 시행 뒤 KRX
/// 일봉 거래량은 하루 전체 누적(한투 `acml_vol`, 애프터 포함)이고 가격은 정규장 값이다
/// (2026-10-22 사용자 최종 결정 — 「그날 거래가 끝난 뒤 확정」). NXT 애프터도 20:00 에 끝난다. 어느 국장 venue 도 이 시각 전에는 그날 봉을 확정·저장하지
/// 않는다. 옛 설정(`.env.example` 에 있던 `CANDLE_UPDATE_AT_KRX=16:10` 등)이 남아 있어도
/// [`venue_update_time`] 이 이 시각으로 올려 쓴다.
pub const KR_DAILY_SETTLE_FLOOR: (u32, u32) = (20, 10);

/// Parse "HH:MM" (KST) → (hour, minute), defaulting to 20:10 on any malformed input.
fn parse_hhmm(s: &str) -> (u32, u32) {
    crate::util::parse_hhmm_tuple(s).unwrap_or(KR_DAILY_SETTLE_FLOOR)
}

/// Per-venue daily update time (KST "HH:MM"), never earlier than
/// [`KR_DAILY_SETTLE_FLOOR`]. `CANDLE_UPDATE_AT_{VENUE}` wins; otherwise krx falls
/// back to `CANDLE_UPDATE_AT` (default 20:10, after the KRX 애프터마켓 20:00 close)
/// and nxt defaults to 20:30 (after the NXT 애프터마켓 ~20:00 close).
pub fn venue_update_time(venue: &str) -> String {
    let configured = configured_venue_update_time(venue);
    if parse_hhmm(&configured) < KR_DAILY_SETTLE_FLOOR {
        let (h, m) = KR_DAILY_SETTLE_FLOOR;
        return format!("{h:02}:{m:02}");
    }
    configured
}

/// The raw configured value (env or default) before the [`KR_DAILY_SETTLE_FLOOR`] clamp.
fn configured_venue_update_time(venue: &str) -> String {
    let v = normalize_venue(venue);
    let key = format!("CANDLE_UPDATE_AT_{}", v.to_uppercase());
    if let Ok(t) = std::env::var(&key) {
        let t = t.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    match v {
        "nxt" => "20:30".to_string(),
        _ => std::env::var("CANDLE_UPDATE_AT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "20:10".to_string()),
    }
}

/// BT #68: a backfill that stopped on a collector pause keeps `paused_resume_pending`.
/// Once collection is allowed again this task continues the same venues/periods;
/// the checkpoint's completed keys make it an exact resume.
const PAUSED_BACKFILL_POLL_SECS: u64 = 30;

/// BT #139: a daily update whose checkpoint still says `running` while no worker
/// runs was interrupted by a restart that booted collectors-paused. Once collection
/// is allowed again, continue it (an expired campaign is handed to the next fire).
#[cfg(test)]
static BT139_INTERRUPTED_UPDATE_LOADS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Reads the (large) update checkpoint once. `Some` = an unexpired interrupted run to
/// continue; an expired one is handed to the next scheduled fire.
fn prepare_interrupted_update_resume(
    data_root: &str,
    kst_now: chrono::NaiveDateTime,
) -> Option<(Vec<String>, Vec<String>, u64)> {
    // A scheduled fire or manual run that already holds the gate owns the checkpoint
    // (its own stale-running path hands over); never supersede underneath it.
    UPDATE_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .ok()?;
    let _guard = crate::backfill_util::AtomicFlagGuard::new(&UPDATE_RUNNING);
    #[cfg(test)]
    BT139_INTERRUPTED_UPDATE_LOADS.fetch_add(1, Ordering::SeqCst);
    let progress = parallel_update::load(data_root).ok()?;
    if !progress.running {
        return None;
    }
    if is_checkpoint_superseded_at(&progress, kst_now) {
        supersede_expired_checkpoint(data_root, kst_now);
        return None;
    }
    let venues = if progress.venues.is_empty() {
        default_update_venues()
    } else {
        progress.venues.clone()
    };
    let periods = if progress.periods.is_empty() {
        parse_periods_arg(None)
    } else {
        progress.periods.clone()
    };
    let throttle_ms = if progress.throttle_ms == 0 { 250 } else { progress.throttle_ms };
    Some((venues, periods, throttle_ms))
}

fn update_resume_blocked(data_root: &str) -> bool {
    collection_gate::automatic_collection_paused(data_root)
        || collection_gate::is_shutting_down(data_root)
        || update_is_running()
}

#[cfg(test)]
fn resume_interrupted_update_if_due_at(
    state: &Arc<EngineState>,
    kst_now: chrono::NaiveDateTime,
) -> bool {
    if update_resume_blocked(&state.data_root) {
        return false;
    }
    match prepare_interrupted_update_resume(&state.data_root, kst_now) {
        Some((venues, periods, throttle_ms)) => spawn_update(state.clone(), venues, periods, throttle_ms),
        None => false,
    }
}

/// The resumer loop's variant: the checkpoint parse runs on the blocking pool so it
/// never stalls a runtime worker.
async fn resume_interrupted_update_if_due_async(
    state: &Arc<EngineState>,
    kst_now: chrono::NaiveDateTime,
) -> bool {
    if update_resume_blocked(&state.data_root) {
        return false;
    }
    let root = state.data_root.clone();
    let prepared = tokio::task::spawn_blocking(move || prepare_interrupted_update_resume(&root, kst_now))
        .await
        .ok()
        .flatten();
    match prepared {
        Some((venues, periods, throttle_ms)) if !update_resume_blocked(&state.data_root) => {
            spawn_update(state.clone(), venues, periods, throttle_ms)
        }
        _ => false,
    }
}

#[cfg(test)]
static BT139_BACKFILL_RESUME_SPAWNS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
static BT144_BACKFILL_STARTUP_RETRY_SPAWNS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
fn resume_paused_backfill_if_due(state: &Arc<EngineState>) -> bool {
    resume_paused_backfill_if_due_mode(state, true, true)
}

/// BT #144: render the retry deadline from the resumer's deterministic KST clock.
fn startup_retry_next_at_string(
    now: chrono::NaiveDateTime,
    delay_secs: u64,
) -> String {
    let next = now + Duration::seconds(delay_secs as i64);
    format!("{}+09:00", next.format("%Y-%m-%dT%H:%M:%S"))
}

/// BT #144: parse the persisted retry deadline back to the resumer's KST clock.
fn startup_retry_next_at_naive(value: &str) -> Option<chrono::NaiveDateTime> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|at| at.with_timezone(&crate::util::kst_offset()).naive_local())
}

fn spawn_backfill_startup_retry(
    state: &Arc<EngineState>,
    progress: &BackfillProgress,
    collector: collection_gate::Writer,
) -> bool {
    let (venues, periods) = if progress.venues.is_empty() || progress.periods.is_empty() {
        (parse_venues("krx,nxt"), parse_periods_arg(None))
    } else {
        (progress.venues.clone(), progress.periods.clone())
    };
    let started = spawn_backfill_mode_with_collector(
        state.clone(),
        venues,
        periods,
        resumed_backfill_throttle_ms(progress.throttle_ms),
        false,
        true,
        Some(collector),
    );
    #[cfg(test)]
    if started {
        BT144_BACKFILL_STARTUP_RETRY_SPAWNS.fetch_add(1, Ordering::SeqCst);
    }
    started
}

/// BT #144 B2/B3: every resumer edit/fire of the retry slot happens under the
/// shared collection writer admission. If maintenance/retirement/shutdown holds
/// the root, the slot is left untouched; `Maintenance::drop` and `Writer::drop`
/// notify `changed`, waking the resumer to service the same slot afterwards.
fn service_backfill_startup_retry(
    state: &Arc<EngineState>,
    now: chrono::NaiveDateTime,
) -> Option<std::time::Duration> {
    let Ok(_writer) = collection_gate::writer(&state.data_root) else {
        return None;
    };
    let progress = current_progress(&state.data_root);
    if !progress.startup_retry_pending {
        return None;
    }
    let next_at = progress
        .startup_retry_next_at
        .as_deref()
        .and_then(startup_retry_next_at_naive);
    match next_at {
        None => {
            if progress.startup_retry_attempts
                >= BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32
            {
                let mut exhausted = load_progress(&state.data_root);
                exhausted.startup_retry_pending = false;
                exhausted.startup_retry_next_at = None;
                exhausted.updated_at = Utc::now().to_rfc3339();
                save_progress(&state.data_root, &exhausted);
                tracing::warn!(
                    attempts = progress.startup_retry_attempts,
                    "candle backfill: startup retry cap reached; stopping"
                );
                None
            } else {
                let attempt = progress.startup_retry_attempts + 1;
                let delay_secs =
                    BACKFILL_STARTUP_RETRY_BACKOFF_SECS[(attempt - 1) as usize];
                let mut scheduled = load_progress(&state.data_root);
                scheduled.startup_retry_pending = true;
                scheduled.startup_retry_attempts = attempt;
                scheduled.startup_retry_next_at =
                    Some(startup_retry_next_at_string(now, delay_secs));
                scheduled.updated_at = Utc::now().to_rfc3339();
                save_progress(&state.data_root, &scheduled);
                tracing::warn!(
                    attempt,
                    delay_secs,
                    "candle backfill: transient startup failure; retry scheduled"
                );
                Some(std::time::Duration::from_secs(
                    delay_secs.min(PAUSED_BACKFILL_POLL_SECS),
                ))
            }
        }
        Some(at) if at <= now => {
            // BT #163: acquire collector admission under the writer guard before
            // clearing the slot. A paused/maintenance/auto-pending/retirement or
            // shutdown refusal leaves the checkpoint and retry budget untouched,
            // and the admitted Writer transfers through the spawned task so no
            // maintenance window can open between clearing the slot and start.
            let Ok(collector) = collection_gate::collector(&state.data_root) else {
                return None;
            };
            let mut firing = load_progress(&state.data_root);
            firing.startup_retry_next_at = None;
            firing.updated_at = Utc::now().to_rfc3339();
            save_progress(&state.data_root, &firing);
            if spawn_backfill_startup_retry(state, &firing, collector) {
                tracing::info!(
                    attempt = firing.startup_retry_attempts,
                    "candle backfill: retrying transient startup failure"
                );
            } else if !collection_gate::automatic_collection_paused(&state.data_root)
                && !collection_gate::is_shutting_down(&state.data_root)
            {
                // Lost the spawn race (another worker owns RUNNING): keep the
                // same retry slot armed, still under writer admission.
                let mut restore = load_progress(&state.data_root);
                restore.startup_retry_next_at = Some(startup_retry_next_at_string(now, 0));
                restore.updated_at = Utc::now().to_rfc3339();
                save_progress(&state.data_root, &restore);
            }
            None
        }
        Some(at) => (at - now).to_std().ok().map(|wait| {
            wait.min(std::time::Duration::from_secs(PAUSED_BACKFILL_POLL_SECS))
        }),
    }
}

/// `include_running`: also continue a checkpoint that merely says `running` (a run a
/// restart that booted paused never continued). That is attempted only at start and
/// on a pause -> resume transition; a run that fails at once leaves `running` set and
/// would otherwise be re-spawned by its own `changed` wake-up forever.
///
/// `allow_paused_resume`: BT #141 — a `paused_resume_pending` checkpoint is likewise
/// attempted only at boot and once per pause -> resume transition; an immediate
/// startup failure leaves the marker set and must not be respawned by collection
/// wake-ups or the poll timer.
fn resume_paused_backfill_if_due_mode(
    state: &Arc<EngineState>,
    include_running: bool,
    allow_paused_resume: bool,
) -> bool {
    if collection_gate::automatic_collection_paused(&state.data_root)
        || collection_gate::is_shutting_down(&state.data_root)
        || is_running()
    {
        return false;
    }
    let progress = current_progress(&state.data_root);
    // BT #144: while a transient startup retry is scheduled/in flight, the
    // resumer's retry state machine owns the next spawn (and its due time).
    if progress.startup_retry_pending {
        return false;
    }
    let resume_running = include_running && progress.running;
    let resume_paused = allow_paused_resume && progress.paused_resume_pending;
    if !(resume_paused || resume_running) {
        return false;
    }
    let (venues, periods) = if resume_running {
        (
            if progress.venues.is_empty() { parse_venues("krx,nxt") } else { progress.venues.clone() },
            if progress.periods.is_empty() { parse_periods_arg(None) } else { progress.periods.clone() },
        )
    } else if progress.venues.is_empty() || progress.periods.is_empty() {
        return false;
    } else {
        (progress.venues.clone(), progress.periods.clone())
    };
    let started = spawn_backfill(
        state.clone(),
        venues,
        periods,
        resumed_backfill_throttle_ms(progress.throttle_ms),
        false,
    );
    #[cfg(test)]
    if started {
        BT139_BACKFILL_RESUME_SPAWNS.fetch_add(1, Ordering::SeqCst);
    }
    started
}

fn spawn_paused_backfill_resumer(state: Arc<EngineState>) {
    spawn_paused_backfill_resumer_with_clock(state, || {
        Utc::now().with_timezone(&crate::util::kst_offset()).naive_local()
    });
}

fn spawn_paused_backfill_resumer_with_clock<F>(state: Arc<EngineState>, kst_now: F)
where
    F: Fn() -> chrono::NaiveDateTime + Send + 'static,
{
    tokio::spawn(async move {
        let changed = collection_gate::changed(&state.data_root);
        // The update checkpoint is read once at start and once per pause -> resume
        // transition, never on ordinary collection events (slot/writer drops) or
        // poll ticks: it is a very large file.
        let mut check_interrupted_on_unpaused = true;
        let mut allow_paused_resume_on_unpaused = true;
        loop {
            if collection_gate::is_shutting_down(&state.data_root) {
                return;
            }
            // Register before checking so a `resume` between the check and the wait
            // cannot be lost.
            let notified = changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let mut check_interrupted = false;
            if collection_gate::automatic_collection_paused(&state.data_root) {
                check_interrupted_on_unpaused = true;
                allow_paused_resume_on_unpaused = true;
            } else if check_interrupted_on_unpaused {
                check_interrupted_on_unpaused = false;
                check_interrupted = true;
                if resume_interrupted_update_if_due_async(&state, kst_now()).await {
                    tracing::info!("candle daily update: collectors resumed; continuing the interrupted update");
                }
                if collection_gate::automatic_collection_paused(&state.data_root) {
                    check_interrupted_on_unpaused = true;
                    allow_paused_resume_on_unpaused = true;
                }
            }
            let mut retry_wait = None;
            let retry_controls = {
                let progress = current_progress(&state.data_root);
                if progress.startup_retry_pending {
                    // BT #144: transient startup contention — bounded backoff,
                    // deterministic clock, no respawn until the deadline.
                    if !collection_gate::automatic_collection_paused(&state.data_root)
                        && !collection_gate::is_shutting_down(&state.data_root)
                        && !is_running()
                    {
                        let now = kst_now();
                        let next_at = progress
                            .startup_retry_next_at
                            .as_deref()
                            .and_then(startup_retry_next_at_naive);
                        match next_at {
                            // A future deadline is read-only; do not take the
                            // writer admission (its drop notifies changed and
                            // would self-wake the wait loop).
                            Some(at) if at > now => {
                                retry_wait = (at - now).to_std().ok().map(|wait| {
                                    wait.min(std::time::Duration::from_secs(
                                        PAUSED_BACKFILL_POLL_SECS,
                                    ))
                                });
                            }
                            _ => {
                                retry_wait = service_backfill_startup_retry(&state, now);
                            }
                        }
                    }
                    true
                } else {
                    false
                }
            };
            if !retry_controls {
                let started = resume_paused_backfill_if_due_mode(
                    &state,
                    check_interrupted,
                    allow_paused_resume_on_unpaused,
                );
                if started {
                    allow_paused_resume_on_unpaused = false;
                    tracing::info!("candle backfill: collectors resumed; continuing the paused backfill");
                }
            }
            if !is_running() {
                let progress = current_progress(&state.data_root);
                if !progress.startup_retry_pending
                    && !progress.paused_resume_pending
                    && !progress.running
                {
                    allow_paused_resume_on_unpaused = true;
                }
            }
            let sleep_for = retry_wait.unwrap_or(std::time::Duration::from_secs(
                PAUSED_BACKFILL_POLL_SECS,
            ));
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(sleep_for) => {}
            }
        }
    });
}

/// Daily scheduler: each venue runs its own incremental update once a day at its own
/// time (KRX 20:10 after its 16:00~20:00 애프터마켓, NXT after its ~20:00 애프터마켓
/// close), so KRX and NXT bars are filled independently. Spawns one loop per venue in
/// `CANDLE_UPDATE_VENUES`. Disabled when `CANDLE_UPDATE_ENABLED=false`.
pub fn spawn_daily_updater(state: Arc<EngineState>) {
    spawn_paused_backfill_resumer(state.clone());
    let enabled = std::env::var("CANDLE_UPDATE_ENABLED")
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
    let throttle_ms = std::env::var("CANDLE_UPDATE_THROTTLE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(250);
    for venue in default_update_venues() {
        let configured = configured_venue_update_time(&venue);
        let effective = venue_update_time(&venue);
        if configured != effective {
            tracing::warn!(
                "candle update time for {venue} is configured as {configured}, before the \
                 Korean after-market settlement; using {effective} instead"
            );
        }
        let (hh, mm) = parse_hhmm(&effective);
        let state = state.clone();
        tokio::spawn(async move {
            let now_kst = || Utc::now().with_timezone(&crate::util::kst_offset()).naive_local();
            // Read the durable checkpoint, including per-coordinate journals.
            // A read error must not turn an interrupted fire into a day's sleep.
            let mut boot_fire = loop {
                match parallel_update::load(&state.data_root) {
                    Ok(progress) => {
                        schedule_breaker_retry_if_needed(&state, &progress);
                        break scheduled_boot_fire(&progress, &venue, now_kst(), (hh, mm));
                    }
                    Err(error) => {
                        tracing::warn!("candle daily startup checkpoint unavailable: {error:#}");
                        tokio::time::sleep(std::time::Duration::from_secs(SCHEDULED_RETRY_POLL_SECS)).await;
                    }
                }
            };
            let mut wait_for_fire = boot_fire.is_none();
            loop {
                if wait_for_fire {
                    tokio::time::sleep(crate::util::wait_until_next_kst_hhmm(hh, mm)).await;
                }
                // Closed dates must still evaluate W/M/Y through N2.
                let periods = scheduled_periods();
                // KR-FIRE-LOSS: a task start is not completion. Until this venue's
                // next fire time, each poll starts the scheduled run unless it
                // already finished for this fire date or collectors are drained;
                // a start after midnight keeps its missed fire date as the target (catch-up),
                // and a long run of the other venue only delays it (07-10 lesson).
                // spawn_update no longer consults the backfill RUNNING lock, so a
                // backfill does not block it (per-file locks inside merge_write).
                let fire_date = boot_fire.take().unwrap_or_else(|| now_kst().date());
                loop {
                    // Enabled before the tick so a lease released in between is not missed.
                    let released = crate::backfill_util::gate_released(UPDATE_LANE, &state.data_root);
                    let released = released.notified();
                    tokio::pin!(released);
                    released.as_mut().enable();
                    let step = scheduled_fire_step(
                        &state,
                        &venue,
                        &periods,
                        throttle_ms,
                        fire_date,
                        now_kst(),
                        (hh, mm),
                    );
                    match step {
                        FireStep::Stop => break,
                        FireStep::Poll => {
                            tokio::time::sleep(std::time::Duration::from_secs(SCHEDULED_RETRY_POLL_SECS)).await;
                        }
                        // An overdue run was asked to yield: start as soon as it
                        // checkpoints and releases, not after the 300 s poll.
                        FireStep::WaitRelease => {
                            tokio::select! {
                                _ = &mut released => {
                                    for _ in 0..100 {
                                        if !update_is_running() { break; }
                                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                    }
                                }
                                _ = tokio::time::sleep(std::time::Duration::from_secs(SCHEDULED_RETRY_POLL_SECS)) => {}
                            }
                        }
                    }
                }
                // Past the next fire time, that fire takes over right away.
                wait_for_fire = now_kst() < next_fire_after(fire_date, (hh, mm));
            }
        });
    }
}

/// Poll cadence of an unfinished scheduled fire (not a setting).
const SCHEDULED_RETRY_POLL_SECS: u64 = 300;

/// Most recent fire, including yesterday's fire when booting after midnight.
fn latest_scheduled_fire(now: chrono::NaiveDateTime, (hh, mm): (u32, u32)) -> NaiveDate {
    if now < now.date().and_hms_opt(hh, mm, 0).expect("valid fire time") {
        now.date() - Duration::days(1)
    } else {
        now.date()
    }
}

fn scheduled_boot_fire(
    progress: &UpdateProgress,
    venue: &str,
    now: chrono::NaiveDateTime,
    fire_hm: (u32, u32),
) -> Option<NaiveDate> {
    // main.rs owns running-checkpoint recovery via spawn_update, which does not
    // mark scheduled completion. Boot polling here would start a second campaign
    // once that recovery releases UPDATE_RUNNING. Only drained runs belong here.
    // BT #131: an expired running checkpoint (zombie) or one a later fire made
    // yield (`superseded`) leaves its date to the latest fire. Not venue-bound:
    // every venue's fire missed with it.
    // BT #68: a same-day merge yield checkpoint must boot both the yielding
    // venue and the later venue that asked it to merge.
    let yielded_for_merge = progress.stopped_because == SAME_DAY_MERGE_YIELD_REASON;
    let superseded = progress.stopped_because.starts_with("superseded")
        || is_checkpoint_superseded_at(progress, now);
    if !superseded
        && !yielded_for_merge
        && (progress.running || progress.stopped_because != "collectors_paused"
            || !progress.venues.iter().any(|v| normalize_venue(v) == normalize_venue(venue)))
    {
        return None;
    }
    let target = parse_target_date(&progress.target_date)?;
    let latest = latest_scheduled_fire(now, fire_hm);
    // A future/manual target cannot fire early. After the next fire, use its
    // ordinary takeover path instead of extending the expired polling window.
    (target <= latest).then_some(latest)
}

/// BT #131: a `running` checkpoint whose target date's next scheduled fire has
/// already passed belongs to a dead process; it must not be resumed.
pub fn is_checkpoint_superseded_at(progress: &UpdateProgress, now: chrono::NaiveDateTime) -> bool {
    if !progress.running {
        return false;
    }
    let Some(target) = parse_target_date(&progress.target_date) else { return false };
    // Legacy checkpoints without venues resume with the default venues (main.rs).
    let venues = if progress.venues.is_empty() {
        default_update_venues()
    } else {
        progress.venues.clone()
    };
    venues
        .iter()
        .map(|venue| next_fire_after(target, parse_hhmm(&venue_update_time(venue))))
        .min()
        .is_some_and(|next| now >= next)
}

/// Boot recovery: turn an expired `running` checkpoint into a resumable stopped
/// one (completed coordinates, failures, coverage stay as saved). Returns true
/// when it was converted, so the caller must not resume it.
pub fn supersede_expired_checkpoint(data_root: &str, now: chrono::NaiveDateTime) -> bool {
    let Ok(mut progress) = parallel_update::load(data_root) else { return false };
    if !is_checkpoint_superseded_at(&progress, now) {
        return false;
    }
    progress.stopped_because = "superseded:next_scheduled_fire".into();
    match stop_update_preserving_progress(data_root, &mut progress) {
        Ok(()) => true,
        Err(error) => {
            tracing::error!("candle daily update: expired checkpoint could not be superseded: {error:#}");
            false
        }
    }
}

/// The venue's next scheduled fire after `fire_date`'s fire (KST).
fn next_fire_after(fire_date: NaiveDate, (hh, mm): (u32, u32)) -> chrono::NaiveDateTime {
    (fire_date + Duration::days(1))
        .and_hms_opt(hh, mm, 0)
        .expect("valid fire time")
}

/// What the scheduler loop does after one poll.
enum FireStep {
    /// This fire is finished or its next fire time arrived.
    Stop,
    /// Poll again after the retry cadence.
    Poll,
    /// An overdue run was asked to yield; poll again when the gate is released.
    WaitRelease,
}

/// One scheduler poll for the fire of `fire_date` at `fire_hm` KST. Returns false
/// (stop polling) once that fire's scheduled update finished or the venue's next
/// fire time arrived; from then on nothing starts for it and the next fire owns it.
#[cfg(test)]
fn scheduled_fire_tick(
    state: &Arc<EngineState>,
    venue: &str,
    periods: &[String],
    throttle_ms: u64,
    fire_date: NaiveDate,
    now_kst: chrono::NaiveDateTime,
    fire_hm: (u32, u32),
) -> bool {
    !matches!(
        scheduled_fire_step(state, venue, periods, throttle_ms, fire_date, now_kst, fire_hm),
        FireStep::Stop
    )
}

fn scheduled_fire_step(
    state: &Arc<EngineState>,
    venue: &str,
    periods: &[String],
    throttle_ms: u64,
    fire_date: NaiveDate,
    now_kst: chrono::NaiveDateTime,
    fire_hm: (u32, u32),
) -> FireStep {
    let root = state.data_root.as_str();
    let at = Utc::now().to_rfc3339();
    let wake = collection_gate::changed(root);
    if scheduled_done(root, venue, fire_date) {
        return FireStep::Stop;
    }
    if now_kst >= next_fire_after(fire_date, fire_hm) {
        tracing::warn!(
            "candle daily update for {venue} ({fire_date}) did not finish before its next scheduled fire; that fire takes over"
        );
        // The run still holding the gate is at most this fire's own date: overdue.
        crate::backfill_util::request_overdue_takeover(
            UPDATE_LANE, root, fire_date, true, venue, &at, Some(&wake),
        );
        return FireStep::Stop;
    }
    if collection_gate::automatic_collection_paused(root) {
        crate::backfill_util::record_deferred_fire(
            UPDATE_LANE, root, venue, fire_date, "collectors_paused", &at,
        );
        return FireStep::Poll;
    }
    // BT #158 r3/r4: a breaker campaign belongs to the breaker retry timer. A
    // scheduled poll waits only when the breaker campaign is for this fire date;
    // an older target keeps yielding to the next scheduled fire (#131).
    if matches!(
        parallel_update::load(root),
        Ok(progress) if progress.stopped_because == "provider_breaker"
            && progress.retry_pending
            && parse_target_date(&progress.target_date) == Some(fire_date)
    ) {
        return FireStep::Poll;
    }
    use crate::backfill_util::TakeoverRequest;
    // An OLDER target date yields to the overdue takeover; a same-day run of
    // another venue is asked to yield cooperatively so this fire can merge its
    // venue into that campaign (BT #68). A venue already in the campaign never
    // requests another yield.
    let takeover = crate::backfill_util::request_overdue_takeover(
        UPDATE_LANE, root, fire_date, false, venue, &at, Some(&wake),
    );
    let merge_yield = if takeover == TakeoverRequest::NotOverdue {
        crate::backfill_util::request_same_day_merge_yield(
            UPDATE_LANE, root, fire_date, venue, &at, Some(&wake),
        )
    } else {
        TakeoverRequest::NotOverdue
    };
    if spawn_scheduled_update(state.clone(), venue.to_string(), periods.to_vec(), throttle_ms, fire_date) {
        tracing::info!("candle daily update for {venue}: scheduled run started");
        crate::backfill_util::clear_deferred_fire(UPDATE_LANE, root, venue);
        return FireStep::Poll;
    }
    if matches!(takeover, TakeoverRequest::Requested | TakeoverRequest::AlreadyRequested) {
        tracing::warn!(
            "candle daily update for {venue} ({fire_date}): overdue run asked to checkpoint and yield"
        );
        crate::backfill_util::record_deferred_fire(
            UPDATE_LANE, root, venue, fire_date, "preempting_overdue", &at,
        );
        FireStep::WaitRelease
    } else if matches!(merge_yield, TakeoverRequest::Requested | TakeoverRequest::AlreadyRequested) {
        tracing::info!(
            "candle daily update for {venue} ({fire_date}): same-day run asked to checkpoint and yield for venue merge"
        );
        crate::backfill_util::record_deferred_fire(
            UPDATE_LANE, root, venue, fire_date, "merging_same_day", &at,
        );
        FireStep::WaitRelease
    } else {
        tracing::warn!(
            "candle daily update for {venue} ({fire_date}) deferred: the update gate is held; retrying"
        );
        crate::backfill_util::record_deferred_fire(
            UPDATE_LANE, root, venue, fire_date, "gate_busy", &at,
        );
        FireStep::Poll
    }
}

/// The scheduled run. Re-checks the day's marker while UPDATE_RUNNING is held (a
/// scheduled run that finished after the poll's read makes this exit), and marks
/// the day done only when this admitted run finished the full scheduled request.
fn spawn_scheduled_update(
    state: Arc<EngineState>,
    venue: String,
    periods: Vec<String>,
    throttle_ms: u64,
    fire_date: NaiveDate,
) -> bool {
    crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        if scheduled_done(&state.data_root, &venue, fire_date) {
            return;
        }
        let mut admitted = false;
        let result =
            run_update_tracked(
                &state, vec![venue.clone()], periods.clone(), throttle_ms, &mut admitted, Some(fire_date), false,
            )
            .await;
        // Only a returned, admitted result that is not drained, is this venue's
        // and covers the scheduled periods finishes the fire. An error (None)
        // is retried by the next poll, bounded by the 300 s cadence and the
        // venue's next fire time.
        let finished = scheduled_run_finished(admitted, result.as_ref(), &venue, &periods);
        if let (true, Some(progress)) = (finished, result.as_ref()) {
            mark_campaign_venues_done(&state.data_root, &venue, progress, fire_date);
        }
    })
}

/// A scheduled run finishes its fire only when admitted, not drained
/// (`collectors_paused`), not stopped by the provider breaker, or superseded by
/// a later fire, and it covers this venue and the scheduled periods.
fn scheduled_run_finished(
    admitted: bool,
    result: Option<&UpdateProgress>,
    venue: &str,
    periods: &[String],
) -> bool {
    admitted
        && result.is_some_and(|progress| {
            progress.stopped_because != "collectors_paused"
                && progress.stopped_because != "provider_breaker"
                && !is_yield_stop(&progress.stopped_because)
                && progress.venues.iter().any(|v| normalize_venue(v) == normalize_venue(venue))
                && periods.iter().all(|period| progress.periods.contains(period))
        })
}

/// BT #68: one finished campaign can cover several venues (same-day merge, or a
/// resumed merged campaign requested for a subset). Every venue it covers has had
/// its scheduled fire finished; marking only the requested one would let the other
/// venue's poll start a second campaign that replaces the merged `_update.json`.
fn mark_campaign_venues_done(
    data_root: &str,
    requested: &str,
    progress: &UpdateProgress,
    fire_date: NaiveDate,
) {
    mark_scheduled_done(data_root, requested, fire_date);
    for venue in &progress.venues {
        mark_scheduled_done(data_root, venue, fire_date);
    }
}

#[cfg(test)]
mod update_checkpoint_tests {
    #[test]
    fn startup_quarantines_only_empty_legacy_backfill_checkpoint() {
        let root_dir = temp_data_root("legacy-quarantine");
        let root = root_dir.as_str().to_owned();
        let path = update_progress_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let empty = serde_json::to_vec(&UpdateProgress::default()).unwrap();
        std::fs::write(&path, &empty).unwrap();
        cleanup_update_journals_at_startup(&root);
        assert!(!path.exists());
        let moved: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("_update.legacy-backfill-quarantined.")
            })
            .collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(std::fs::read(moved[0].path()).unwrap(), empty);
    }
    #[test]
    fn startup_keeps_real_scope_blocked_checkpoint() {
        let root_dir = temp_data_root("scope-blocked-keep");
        let root = root_dir.as_str().to_owned();
        let path = update_progress_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut progress = UpdateProgress::default();
        progress.campaign_id = "kr-equity-2026-12-11-1".into();
        progress.updated_at = "2026-12-11T11:10:00+00:00".into();
        progress.stopped_because = "scope_blocked".into();
        progress.scope_blocks.insert(
            "universe:listing_validity".into(),
            UpdateScopeBlock::default(),
        );
        let bytes = serde_json::to_vec(&progress).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        cleanup_update_journals_at_startup(&root);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    mod bt121_backfill;
    mod bt160_backfill;
    mod bt136_closed_day;
    mod bt147_b;
    mod bt147_mem_async;
    mod genbusy;
    mod bt68_throughput;
    mod bt68_same_day_merge_yield;
    mod bt131_takeover_boundary;
    mod bt139_boot_paused_resume;
    mod bt144_backfill_start_retry;
    mod bt163_backfill_retry_followups;
    mod bt148_forming_daily;
    mod bt158_breaker_provisional;
    mod cal0c_target;
    mod cal0h_periods;
    mod fire_loss;
    mod halt1;
    mod kh1;
    mod bt126_f2 {
        use super::super::kis_pages;
        use super::*;
        #[tokio::test(flavor = "current_thread")]
        async fn bt126_f2_kr_background_collector_reads_csv_off_tokio_runtime_thread() {
            let runtime_tid = std::thread::current().id();
            let root_dir = temp_data_root("bt126-f2-kr");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            crate::collection_targets::test_admit(&root, &["005930"], &[]);
            let app = axum::Router::new().route(
                "/internal/candle-ingestion/domestic-equity/:code",
                axum::routing::get(
                    |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| async move {
                        let end = q["time"].clone();
                        let rows: Vec<Value> = (0..380)
                            .map(|i| 540 + i)
                            .chain(std::iter::once(930))
                            .rev()
                            .map(|m| format!("{:02}{:02}00", m / 60, m % 60))
                            .filter(|t| *t <= end)
                            .take(120)
                            .map(|t| serde_json::json!({"stck_bsop_date":"20260930","stck_cntg_hour":t,
                                "stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99","stck_prpr":"100","cntg_vol":"2"}))
                            .collect();
                        let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                        axum::Json(serde_json::json!({"request":q,
                            "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
                    },
                ),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let state = fixture_engine_with_gateway(&root, None, &url);
            let task = task("krx:005930:1m");
            let mut p = UpdateProgress {
                campaign_id: "bt126-f2".into(),
                target_date: "2026-09-30".into(),
                ..Default::default()
            };
            let id = coordinate_id(&p, &task);
            p.coordinates.insert(
                id.clone(),
                UpdateCoordinateState {
                    kis_pages: Some(kis_pages::Journal::new("1m", "20260930", "20260930").unwrap()),
                    ..Default::default()
                },
            );
            let _ = kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true).await;
            let csv = csv_path(&root, "krx", "1m", "005930");
            let seen = crate::candle_csv::test_async_read_threads(&csv);
            assert!(!seen.is_empty());
            assert!(seen.iter().all(|t| *t != runtime_tid), "collect: {seen:?}");
            // Committed-intent recovery reads through the same blocking helper.
            let loaded = parallel_update::load(&root).unwrap();
            let journal = loaded.coordinates[&id].kis_pages.as_ref().unwrap();
            let joined = journal
                .pages
                .iter()
                .map(|page| page.provider_document_id.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let intent = format!("kh1:batch:{}", crate::candle_csv::sha(joined.as_bytes()));
            let mut resumed = loaded.clone();
            let before = crate::candle_csv::test_async_read_threads(&csv).len();
            let coordinate = resumed.coordinates.get_mut(&id).unwrap();
            coordinate.execution_state = UpdateExecutionState::KisInflight;
            coordinate.commit_intent = Some(intent);
            let _ = parallel_update::recover_committed_async(&root, &mut resumed, &task).await;
            let after = crate::candle_csv::test_async_read_threads(&csv);
            assert!(after.len() > before, "recover must read via read_async");
            assert!(after.iter().all(|t| *t != runtime_tid), "recover: {after:?}");
            server.abort();
        }
    }
    /// BT #137: a KR backfill yields to a regular update only after every leg in
    /// flight is drained, and drain / shutdown end the yield at once.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn bt137_kr_backfill_drains_inflight_before_yielding_and_exits_on_pause_and_shutdown() {
        let _serial = crate::test_update_gate::kr().await;
        let root_dir = temp_data_root("bt137-kr-backfill");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::ensure_migrated(&root).expect("collection targets");
        let list: Vec<Symbol> = (1..=6)
            .map(|n| Symbol { name: format!("fx{n}"), code: format!("{n:06}"), market: "KOSPI".to_string() })
            .collect();
        let path = Path::new(&root).join("shared/catalog/kr/symbols.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(&list).unwrap()).unwrap();

        // Each leg walks one short page instead of ~168 (BT #143): the parked legs must
        // stay far from the 30 s HTTP timeout of kis_pages.
        let short_floor = (crate::util::today_kst_date() - Duration::days(3)).format("%Y%m%d").to_string();
        let _floor = TestBackfillFloorGuard::set(&root, short_floor);

        struct Parked(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for Parked {
            fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); }
        }
        let (first_gate, first_wait) = tokio::sync::watch::channel(false);
        let (rest_gate, rest_wait) = tokio::sync::watch::channel(false);
        let (seen_tx, mut seen_rx) = tokio::sync::watch::channel(0usize);
        let parked_rest = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let parked_by_handler = parked_rest.clone();
        let seen = Arc::new(Mutex::new(HashSet::<String>::new()));
        let seen_by_handler = seen.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-equity/:code",
            axum::routing::get(
                move |axum::extract::Path(code): axum::extract::Path<String>,
                      axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                    let (seen, mut first, mut rest) = (seen_by_handler.clone(), first_wait.clone(), rest_wait.clone());
                    let (seen_tx, parked) = (seen_tx.clone(), parked_by_handler.clone());
                    async move {
                        // Count a parked leg before announcing it, and keep the guard alive
                        // until the leg is released.
                        let _parked = if matches!(code.as_str(), "000002" | "000003" | "000004") {
                            parked.fetch_add(1, Ordering::SeqCst);
                            Some(Parked(parked.clone()))
                        } else {
                            None
                        };
                        {
                            // Announce inside the lock so a smaller count cannot overwrite a larger one.
                            let mut seen = seen.lock().unwrap();
                            seen.insert(code.clone());
                            seen_tx.send_replace(seen.len());
                        }
                        match code.as_str() {
                            "000001" => { let _ = first.wait_for(|open| *open).await; }
                            "000002" | "000003" | "000004" => { let _ = rest.wait_for(|open| *open).await; }
                            _ => {}
                        }
                        let from = query.get("from").cloned().unwrap_or_default();
                        let to = query.get("to").cloned().unwrap_or_default();
                        let raw = serde_json::json!({"rt_cd":"0","msg_cd":"MCA00000","msg1":"ok","output2":[]}).to_string();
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
        let state = fixture_engine_with_gateway(&root, None, &url);
        let status = |field: &str| collection_gate::control(&root, "status").unwrap()[field].as_u64().unwrap();
        // Wait for a gate state change until `ready`; the waiter is registered before each check.
        async fn wait_gate(root: &str, ready: impl Fn() -> bool) -> std::result::Result<(), tokio::time::error::Elapsed> {
            let changed = collection_gate::changed(root);
            tokio::time::timeout(std::time::Duration::from_secs(60), async {
                loop {
                    let notified = changed.notified();
                    tokio::pin!(notified);
                    notified.as_mut().enable();
                    if ready() { break; }
                    notified.await;
                }
            })
            .await
        }

        let run = tokio::spawn(run_backfill(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false));
        // cap legs (default 4) are in flight at the provider.
        let cap = collection_gate::cap();
        assert!(cap >= 2, "the drain order needs at least two legs in flight");
        tokio::time::timeout(std::time::Duration::from_secs(60), seen_rx.wait_for(|&n| n >= cap))
            .await
            .expect("cap legs must reach the provider")
            .unwrap();
        assert_eq!(seen.lock().unwrap().len(), cap);
        // A regular update starts while leg 1 is still out; every other leg is parked.
        let mark = crate::backfill_util::RegularUpdateMark::new("kr", &root);
        first_gate.send(true).unwrap();
        wait_gate(&root, || status("inflight") < cap as u64 && collection_gate::coordinate_lock(&root, "krx", "D", "000001").try_lock().is_ok())
            .await
            .expect("leg 1 must finish and release its slot");
        assert_eq!(status("inflight"), cap as u64 - 1, "legs are still in flight; the yield must wait for them");
        assert_eq!(parked_rest.load(Ordering::SeqCst), cap - 1, "parked legs must still be waiting at the provider, not timed out");
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(status("inflight"), cap as u64 - 1, "legs are still in flight; the yield must wait for them");
        assert_eq!(parked_rest.load(Ordering::SeqCst), cap - 1);
        rest_gate.send(true).unwrap();
        // The parked legs keep being polled and finish: nothing is left holding a
        // slot, a writer or a coordinate lock while the backfill yields.
        let drained = wait_gate(&root, || status("inflight") == 0 && status("writers") == 2).await;
        assert!(drained.is_ok(), "inflight legs must be polled to completion before yielding: {:?} {:?}", seen.lock().unwrap(), collection_gate::control(&root, "status").unwrap());
        // run_backfill itself holds two writers (maintenance + collector); legs hold none.
        assert_eq!(status("writers"), 2, "no leg writer may remain while yielding");
        for code in ["000001", "000002", "000003", "000004"] {
            assert!(collection_gate::coordinate_lock(&root, "krx", "D", code).try_lock().is_ok(),
                "coordinate lock of {code} must be free while yielding");
        }
        assert!(!run.is_finished(), "the backfill is parked in its yield");
        assert!(seen.lock().unwrap().len() <= cap, "no new leg starts while a regular update runs");
        // Drain ends the yield and run_backfill leaves a resumable checkpoint.
        collection_gate::control(&root, "drain").unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(60), run).await.expect("drain must end the yield").unwrap();
        assert_eq!((status("writers"), status("inflight")), (0, 0));
        let progress = load_progress(&root);
        assert!(progress.paused_resume_pending);
        assert!(!progress.running);
        drop(mark);
        server.abort();

        // Drain ends a yield that a live regular update would otherwise hold. The yield
        // is run directly so run_backfill's own pause check cannot bypass it.
        let drain_dir = temp_data_root("bt137-kr-drain");
        let drain_root = drain_dir.as_str().to_owned();
        let _drain_mark = crate::backfill_util::RegularUpdateMark::new("kr", &drain_root);
        let drain_waiting = tokio::spawn({
            let drain_root = drain_root.clone();
            async move { crate::backfill_util::yield_to_regular_update("kr", &drain_root, "bt137").await }
        });
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!drain_waiting.is_finished());
        collection_gate::control(&drain_root, "drain").unwrap();
        tokio::time::timeout(std::time::Duration::from_millis(1000), drain_waiting)
            .await
            .expect("drain must end the yield")
            .unwrap();

        // Shutdown ends a yield that a live regular update would otherwise hold.
        let other_dir = temp_data_root("bt137-kr-shutdown");
        let other = other_dir.as_str().to_owned();
        let _held = crate::backfill_util::RegularUpdateMark::new("kr", &other);
        let waiting = tokio::spawn({
            let other = other.clone();
            async move { crate::backfill_util::yield_to_regular_update("kr", &other, "bt137").await }
        });
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!waiting.is_finished());
        collection_gate::begin_shutdown(&other);
        tokio::time::timeout(std::time::Duration::from_millis(1000), waiting)
            .await
            .expect("shutdown must end the yield")
            .unwrap();
    }
    mod mk2;
    #[tokio::test]
    async fn cal0_reconcile_kr2_requests_and_merges_every_expected_daily_row() {
        cal0_reconcile_kr2_merge(false).await;
    }
    #[tokio::test]
    async fn cal0_kr2_missing_provider_day_remains_in_calendar_denominator() {
        cal0_reconcile_kr2_merge(true).await;
    }
    async fn cal0_reconcile_kr2_merge(omit_day: bool) {
        use crate::data_integrity_ledger::cal0_weekday_tests as fixture;
        let root_dir = temp_data_root("cal0-kr2-merge");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        fixture::install(Path::new(&root));
        // Operational C1 state: D through 2026-09-04 was collected, so the H4 ②
        // catch-up does not mix into this same-day KR-2 chain (CAL-0c).
        seed_daily_settled(&root, "krx", "2026-09-04");
        // The KRX D update runs after the 20:10 KST settlement (KRX after-market).
        let now = fixture::now() + chrono::Duration::hours(4);
        let calendar = crate::data_integrity_ledger::reconcile_market_calendar(&root, now).unwrap();
        let fixture_rows =
            crate::candle_csv::read(&Path::new(&root).join("candle-store/index/krx/D/001.csv"))
                .unwrap();
        // The denominator comes from confirmed dates, independently of the
        // provider payload (which can omit an otherwise expected day).
        let expected: std::collections::BTreeSet<_> = calendar
            .entries
            .iter()
            .filter(|e| {
                e.market == "kr"
                    && e.venue == "krx"
                    && e.state == crate::data_integrity_ledger::CalendarState::ConfirmedOpen
                    && e.date.as_str() >= "20260824"
                    && e.date.as_str() <= "20260923"
            })
            .map(|e| {
                chrono::NaiveDate::parse_from_str(&e.date, "%Y%m%d")
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp()
            })
            .collect();
        let missing = *expected.iter().next_back().unwrap();
        assert_eq!(expected.len(), 14);
        // Replace only the task-planning stub with the existing real writer path.
        std::fs::remove_file(Path::new(&root).join("candle-ingestion/series-date-ledger.json"))
            .unwrap();
        merge_write(
            &root,
            "krx",
            "D",
            "000001",
            &[fixture_rows[0].candle.clone()],
        )
        .await
        .unwrap();
        let provider = provider(
            &root,
            fixture_rows
                .iter()
                .filter(|r| !omit_day || r.candle.ts != missing)
                .cloned()
                .collect(),
        )
        .await;
        let requests = provider.requests.clone();
        let state = provider.state.clone();
        struct Replay<'a>(&'a EngineState, chrono::DateTime<Utc>);
        impl UpdateExecutor for Replay<'_> {
            fn execute<'a>(
                &'a mut self,
                task: &'a UpdateTask,
                provider: UpdateProvider,
                target: &'a str,
            ) -> Pin<
                Box<
                    dyn Future<
                            Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
                        > + Send
                        + 'a,
                >,
            > {
                Box::pin(async move {
                    assert!(matches!(provider, UpdateProvider::Kis));
                    let rows = collect_kis_fixture_at(
                        self.0,
                        &task.venue,
                        &task.code,
                        &task.period,
                        target,
                        true,
                        None,
                        self.1,
                        task.catch_up.as_ref(),
                    )
                    .await
                    .map_err(|e| classify_attempt_error(UpdateProvider::Kis, e))?;
                    Ok(UpdateProviderSuccess::Complete {
                        rows,
                        proof_ids: vec![],
                    })
                })
            }
        }
        let mut replay = Replay(&state, now);
        let second = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            now,
            fixture_timing(),
            &mut replay,
        )
        .await
        .unwrap();
        assert_eq!(second.total, 1);
        assert_eq!(second.done, 1);
        // The provider-omitted target day stays in the calendar denominator
        // (merge unchanged) and, since CAL-0c 수리 4, is an LS failure that
        // uses the ordinary retry + KIS supplement budget before settling.
        assert_eq!(second.errors, usize::from(omit_day));
        assert_eq!(second.coverage_complete, !omit_day);
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), if omit_day { 4 } else { 2 });
        for walk in sent.chunks_exact(2) {
            assert_daily_suffix_then_empty_prefix(walk, "20260824", "20260923", "20260904");
        }
        let actual: std::collections::BTreeSet<_> = read_candles(&root, "krx", "D", "000001")
            .iter()
            .map(|c| c.ts)
            .collect();
        let absent: Vec<_> = expected.difference(&actual).copied().collect();
        assert_eq!(absent, if omit_day { vec![missing] } else { vec![] });
        assert_eq!(actual.difference(&expected).count(), 0);
        println!(
            "CAL-0b BoundaryPlan -> KR-2 -> t8451 -> merge: expected={} actual={} missing={}",
            expected.len(),
            actual.len(),
            absent.len()
        );
        provider.server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
    use super::*;
    use std::collections::VecDeque;

    /// CAL-0c H6 shared fixture (lives with the admitted KR writer owner):
    /// the request shape of the KR-2 daily-chart transport.
    fn assert_daily_chart_request(request: &Value, sdate: &str, edate: &str) {
        assert_eq!(request["period"], "D");
        assert_eq!(request["from"], sdate);
        assert_eq!(request["to"], edate);
    }

    // A short D suffix does not finish its window: verify the precise next
    // prefix and its empty response, rather than merely increasing call counts.
    fn assert_daily_suffix_then_empty_prefix(sent: &[Value], from: &str, to: &str, first: &str) {
        assert_eq!(sent.len(), 2);
        assert_daily_chart_request(&sent[0], from, to);
        let dates = sent[0]["returned_dates"].as_array().unwrap();
        assert!(!dates.is_empty() && dates.len() < 100);
        assert_eq!(dates.iter().map(|d| d.as_str().unwrap()).min(), Some(first));
        let prefix_end = NaiveDate::parse_from_str(first, "%Y%m%d").unwrap()
            .pred_opt().unwrap().format("%Y%m%d").to_string();
        assert_daily_chart_request(&sent[1], from, &prefix_end);
        assert_eq!(sent[1]["returned_dates"], serde_json::json!([]));
    }

    /// Loopback t8451 provider. `last_date` (YYYYMMDD, shared) caps the rows it
    /// returns so a test can model "today's row not yet published".
    #[allow(clippy::too_many_arguments)]
    async fn collect_kis_fixture_at(
        state: &EngineState,
        venue: &str,
        code: &str,
        period: &str,
        target: &str,
        _rebase: bool,
        _cap: Option<u8>,
        now: DateTime<Utc>,
        plan: Option<&PeriodCompletion>,
    ) -> Result<usize> {
        match update_symbol_period_kis_at(state, venue, code, period, target, now, plan).await? {
            UpdateProviderSuccess::Complete { rows, .. } => Ok(rows),
            _ => anyhow::bail!("provider_empty"),
        }
    }
    async fn retired_ls_sends_zero(period: &str) {
        let root_dir = temp_data_root("p5b-retired-ls");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let state = fixture_engine(
            &root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{}",
                listener.local_addr().unwrap()
            ))),
        );
        let t = task(&format!("krx:000001:{period}"));
        let error = update_symbol_period_ls(&state, &t, "2026-09-04", true, None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("provider_retired"));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), listener.accept())
                .await
                .is_err()
        );
    }
    struct Provider {
        requests: Arc<Mutex<Vec<Value>>>,
        last_date: Arc<Mutex<String>>,
        /// CAL-0c F02: KST dates (YYYYMMDD) the minute transport has bars for.
        minute_dates: Arc<Mutex<Vec<String>>>,
        state: Arc<EngineState>,
        server: tokio::task::JoinHandle<()>,
    }

    async fn provider(root: &str, rows: Vec<crate::candle_csv::Row>) -> Provider {
        // Unit 2: KIS stock pages always read the bad-row state (boot runs ensure_migrated).
        if !crate::provider_bad_rows::path(root).exists() {
            crate::provider_bad_rows::tests::initialize(root);
        }
        let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
        let last_date = Arc::new(Mutex::new("99999999".to_string()));
        let minute_dates = Arc::new(Mutex::new(Vec::<String>::new()));
        let (seen, cap, minutes) = (requests.clone(), last_date.clone(), minute_dates.clone());
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:code",axum::routing::get(
            move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String,String>>| {
                let (seen,cap,minutes,rows) = (seen.clone(),cap.clone(),minutes.clone(),rows.clone());
                async move {
                    let cap = cap.lock().unwrap().clone();
                    let from = &q["from"]; let to = &q["to"];
                    let payload: Vec<Value> = if q["period"] == "1m" {
                        minutes.lock().unwrap().iter().filter(|d| *d >= from && *d <= to)
                            .flat_map(|date| ["090000","151500"].map(|time| serde_json::json!({"stck_bsop_date":date,"stck_cntg_hour":time,"stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99","stck_prpr":"100","cntg_vol":"10"}))).collect()
                    } else { rows.iter().map(|r| &r.candle).map(|c|(DateTime::from_timestamp(c.ts,0).unwrap().format("%Y%m%d").to_string(),c))
                        .filter(|(d,_)| d >= from && d <= to && d <= &cap)
                        .map(|(d,c)|serde_json::json!({"stck_bsop_date":d,"stck_oprc":c.open.to_string(),"stck_hgpr":c.high.to_string(),"stck_lwpr":c.low.to_string(),"stck_clpr":c.close.to_string(),"acml_vol":c.volume.to_string()})).collect() };
                    let mut request = serde_json::to_value(&q).unwrap();
                    if q["period"] == "D" {
                        request["returned_dates"] = serde_json::json!(payload.iter()
                            .map(|row| row["stck_bsop_date"].clone()).collect::<Vec<_>>());
                    }
                    seen.lock().unwrap().push(request);
                    let raw = serde_json::json!({"rt_cd":"0","output2":payload}).to_string();
                    axum::Json(serde_json::json!({"request":q,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
                }
            })).route("/v2/execute",axum::routing::post(||async { panic!("U5: LS domestic send must remain zero"); #[allow(unreachable_code)] "" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(
            root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            &url,
        );
        Provider {
            requests,
            last_date,
            minute_dates,
            state,
            server,
        }
    }

    #[tokio::test]
    async fn b26_kr_force_cannot_send_disabled_or_unified_minutes() {
        use crate::collection_targets::{self as targets, Market};
        let root_dir = temp_data_root("b26-kr-force");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        targets::test_admit(&root, &["000001"], &[]);
        let mock = provider(&root, Vec::new()).await;
        let policy = targets::path(&root, Market::Kr);
        let mut doc: Value = serde_json::from_slice(&std::fs::read(&policy).unwrap()).unwrap();
        doc["minute_collection_default"] = serde_json::json!(false);
        std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
        run_backfill(mock.state.clone(), vec!["krx".into(), "nxt".into(), "unified".into()],
            vec!["1m".into()], 0, true).await;
        assert!(mock.requests.lock().unwrap().is_empty());
        assert!(load_progress(&root).completed.is_empty());

        doc["minute_collection_default"] = serde_json::json!(true);
        std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
        run_backfill(mock.state, vec!["unified".into()], vec!["1m".into()], 0, true).await;
        assert!(mock.requests.lock().unwrap().is_empty());
        assert!(load_progress(&root).completed.is_empty());
        mock.server.abort();
        let _ = mock.server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    struct KisGateway {
        url: String,
        queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
        server: tokio::task::JoinHandle<()>,
    }

    async fn kis_gateway(dates: Vec<String>) -> KisGateway {
        let queries = Arc::new(Mutex::new(Vec::new()));
        let seen = queries.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-equity/:code",
            axum::routing::get(
                move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                    let (seen, dates) = (seen.clone(), dates.clone());
                    async move {
                        seen.lock().unwrap().push(query.clone());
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
                        (axum::http::StatusCode::OK, axum::Json(serde_json::json!({
                            "request": {"from": from, "to": to},
                            "response": serde_json::from_str::<Value>(&raw).unwrap(),
                            "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                            "raw_response": raw,
                        })))
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        KisGateway {
            url,
            queries,
            server,
        }
    }

    /// Drops `write_master`'s task-planning stub so the real M2 writer ledger
    /// (opened by `merge_write`) owns this isolated root (CAL-0c 수리 1 fixture).
    fn use_real_writer_ledger(root: &str) {
        std::fs::remove_file(Path::new(root).join("candle-ingestion/series-date-ledger.json"))
            .unwrap();
    }

    pub(super) fn fixture_engine(root: &str, ls_auth: Option<crate::ls_rest::LsAuth>) -> Arc<EngineState> {
        fixture_engine_with_gateway(root, ls_auth, "http://127.0.0.1:1")
    }

    /// CAL-0c 수리 5: same fixture with a loopback KIS gateway.
    fn fixture_engine_with_gateway(
        root: &str,
        ls_auth: Option<crate::ls_rest::LsAuth>,
        gateway: &str,
    ) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: gateway.into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        })
    }

    fn task(key: &str) -> UpdateTask {
        let mut parts = key.splitn(3, ':');
        UpdateTask {
            venue: parts.next().unwrap_or("krx").to_string(),
            code: parts.next().unwrap_or_default().to_string(),
            period: parts.next().unwrap_or("D").to_string(),
            key: key.to_string(),
            catch_up: None,
        }
    }

    fn temp_data_root(label: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("candle-update-{label}"))
    }

    #[test]
    fn update_resume_cursor_uses_exact_key_or_sorted_insertion_point() {
        let tasks = vec![task("krx:000001:D"), task("krx:000003:D")];
        assert_eq!(update_resume_index(&tasks, "krx:000001:D"), 0);
        assert_eq!(update_resume_index(&tasks, "krx:000002:D"), 1);
        assert_eq!(update_resume_index(&tasks, "krx:000003:D"), 1);
        assert_eq!(update_resume_index(&tasks, "krx:999999:D"), 2);
        assert_eq!(update_resume_index(&tasks, ""), tasks.len());
    }

    #[test]
    fn update_checkpoint_round_trips_resume_contract_atomically() {
        let root_dir = temp_data_root("roundtrip");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let checkpoint = UpdateProgress {
            running: true,
            retry_pending: true,
            stopped_because: "task_failed".to_string(),
            target_date: "2026-08-24".to_string(),
            total: 12,
            done: 5,
            errors: 1,
            current: "krx:000005:D".to_string(),
            next_key: "krx:000006:D".to_string(),
            periods: vec!["D".to_string()],
            venues: vec!["krx".to_string()],
            throttle_ms: 250,
            started_at: "2026-08-24T07:10:00Z".to_string(),
            updated_at: "2026-08-24T07:20:00Z".to_string(),
            finished_at: None,
            failures: BTreeMap::from([(
                "krx:000006:D".to_string(),
                UpdateFailure {
                    attempts: 1,
                    last_error: "fixture failure".to_string(),
                    last_failed_at: "2026-08-24T07:20:00Z".to_string(),
                    resolved_at: None,
                },
            )]),
            ..UpdateProgress::default()
        };
        save_update_progress(&root, &checkpoint).expect("save checkpoint");
        let loaded = current_update_progress(&root);
        assert!(loaded.running);
        assert_eq!(loaded.done, 5);
        assert_eq!(loaded.next_key, "krx:000006:D");
        assert!(loaded.retry_pending);
        assert_eq!(loaded.stopped_because, "task_failed");
        assert_eq!(loaded.failures["krx:000006:D"].attempts, 1);
        assert_eq!(loaded.venues, vec!["krx"]);
        assert!(!update_progress_path(&root)
            .with_extension("json.tmp")
            .exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn old_or_partial_update_checkpoint_defaults_new_fields() {
        let loaded: UpdateProgress = serde_json::from_str(r#"{"running":true,"done":3}"#).unwrap();
        assert!(loaded.running);
        assert_eq!(loaded.done, 3);
        assert!(loaded.next_key.is_empty());
        assert!(loaded.venues.is_empty());
    }

    fn write_master(root: &str, codes: &[&str]) {
        crate::candle_due::fixtures::write_ledgers(root, codes);
        // C3: 작업 집합 = 수집 대상 실효 집합 — 이행 기록(전체)이 있어야 마스터를 돈다.
        crate::collection_targets::ensure_migrated(root).expect("collection targets");
        let path = Path::new(root).join("shared/catalog/kr/symbols.json");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir master");
        let symbols = codes
            .iter()
            .map(|code| Symbol {
                code: (*code).to_string(),
                name: format!("fixture-{code}"),
                market: "KOSPI".to_string(),
            })
            .collect::<Vec<_>>();
        std::fs::write(path, serde_json::to_vec(&symbols).expect("encode master"))
            .expect("write master");
    }

    fn write_nxt_roster(root: &str, covers_to: &str, codes: &[&str]) {
        let path = nxt_roster_path(root);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir roster");
        let entries = codes
            .iter()
            .map(|code| ((*code).to_string(), serde_json::json!({"last": covers_to})))
            .collect::<serde_json::Map<_, _>>();
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "covers_to": covers_to,
                "codes": entries,
            }))
            .expect("encode roster"),
        )
        .expect("write roster");
    }

    #[tokio::test]
    async fn w1_nxt_backfill_batches_roster_skips_across_restart() {
        let root_dir = temp_data_root("w1-nxt-backfill");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let codes: Vec<_> = (1..=32).map(|number| format!("{number:06}")).collect();
        write_master(&root, &codes.iter().map(String::as_str).collect::<Vec<_>>());
        let today = crate::util::today_kst_date().format("%Y%m%d").to_string();
        write_nxt_roster(&root, &today, &["999999"]);
        let expected: HashSet<_> = codes.iter().map(|code| completed_key("nxt", code, "D")).collect();

        for _ in 0..2 {
            TEST_BACKFILL_PROGRESS_SAVES.with(|count| count.set(0));
            run_backfill(fixture_engine(&root, None), vec!["nxt".into()], vec!["D".into()], 0, false).await;
            let stored = load_progress(&root);
            assert_eq!(stored.completed, expected);
            assert_eq!(stored.done, expected.len());
            assert_eq!(stored.errors, 0);
            assert!(!stored.running);
            assert_eq!(TEST_BACKFILL_PROGRESS_SAVES.with(std::cell::Cell::get), 2);
        }
    }

    fn fixture_error(kind: UpdateErrorKind, class: &str, message: &str) -> UpdateAttemptError {
        UpdateAttemptError {
            kind,
            error_class: class.to_string(),
            message: message.to_string(),
            retry_after_secs: None,
            proof_ids: vec![format!("proof-{class}")],
            basis_change: None,
        }
    }

    #[derive(Default)]
    struct FixtureExecutor {
        calls: Vec<String>,
        busy_coordinates: BTreeMap<String, usize>,
        storage_failure_coordinates: HashSet<String>,
        admission_calls: BTreeMap<String, usize>,
        /// CAL-0c 수리 2: task keys whose target row the fake provider "omits".
        missing_target: HashSet<String>,
        halt_prepares: Arc<std::sync::atomic::AtomicUsize>,
        scripted: BTreeMap<
            String,
            VecDeque<std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>,
        >,
    }

    impl FixtureExecutor {
        fn push(
            &mut self,
            key: &str,
            provider: UpdateProvider,
            outcome: std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
        ) {
            self.scripted
                .entry(format!("{key}:{}", provider.as_str()))
                .or_default()
                .push_back(outcome);
        }
    }

    impl UpdateExecutor for FixtureExecutor {
        fn prepare_halt<'a>(
            &'a mut self,
            _date: &'a str,
        ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
            self.halt_prepares
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { None })
        }

        fn coordinate_write(
            &mut self,
            data_root: &str,
            task: &UpdateTask,
        ) -> crate::series_ledger_store::Result<crate::series_ledger_store::RuntimeWritePermit>
        {
            *self.admission_calls.entry(task.key.clone()).or_default() += 1;
            if self.storage_failure_coordinates.contains(&task.key) {
                return Err(crate::series_ledger_store::StoreError::new(
                    crate::series_ledger_store::ErrorKind::StorageUnavailable,
                    "disk unavailable",
                ));
            }
            if let Some(remaining) = self.busy_coordinates.get_mut(&task.key) {
                if *remaining > 0 {
                    *remaining -= 1;
                    return Err(crate::series_ledger_store::StoreError::new(
                        crate::series_ledger_store::ErrorKind::GenerationBusy,
                        "parser occupied",
                    ));
                }
            }
            crate::series_ledger_store::runtime_write(data_root)
        }

        fn contention_retry_delay(&self, _: usize) -> std::time::Duration {
            std::time::Duration::ZERO
        }

        // It never writes the store; a scripted success stands for a stored row.
        fn target_row_stored(&self, _: &str, task: &UpdateTask, _: &str) -> bool {
            !self.missing_target.contains(&task.key)
        }

        fn execute<'a>(
            &'a mut self,
            task: &'a UpdateTask,
            provider: UpdateProvider,
            _target_date: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                    + Send
                    + 'a,
            >,
        > {
            let call = format!("{}:{}", task.key, provider.as_str());
            self.calls.push(call.clone());
            let outcome = self
                .scripted
                .get_mut(&call)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| {
                    Ok(UpdateProviderSuccess::Complete {
                        rows: 1,
                        proof_ids: Vec::new(),
                    })
                });
            Box::pin(async move { outcome })
        }
    }

    fn fixture_timing() -> UpdateTiming {
        UpdateTiming {
            transient_retry: [std::time::Duration::ZERO; 2],
            deterministic_retry: std::time::Duration::ZERO,
            throttle: std::time::Duration::ZERO,
            window: None,
            manual: false,
        }
    }

    fn fixture_now() -> chrono::DateTime<Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-09-04T12:10:00Z")
            .expect("fixture time")
            .with_timezone(&Utc)
    }

    fn set_calendar_state(root: &str, date: &str, state: &str) {
        let path = Path::new(root).join("shared/market-calendar/market-ledger.json");
        let mut ledger: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for entry in ledger["entries"].as_array_mut().unwrap() {
            if entry["market"] == "kr" && entry["venue"] == "krx" && entry["date"] == date {
                entry["state"] = serde_json::json!(state);
            }
        }
        std::fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    }

    /// CAL-0c: durable "this D target already executed" state, so fixtures that
    /// assert the pre-existing same-day behaviour are not mixed with a catch-up.
    fn seed_daily_settled(root: &str, venue: &str, date: &str) {
        let mut progress = current_update_progress(root);
        let universe = load_target_symbols(root).unwrap().proof_id;
        for period in ["D".to_string()].into_iter().chain(minute_periods()) {
            progress.daily_coverage.insert(
                format!("{venue}:{period}"),
                DailyCoverage {
                    date: date.into(),
                    universe_proof_id: universe.clone(),
                    ..DailyCoverage::default()
                },
            );
        }
        save_update_progress(root, &progress).unwrap();
    }

    #[test]
    fn daily_update_window_days_validates_d_only() {
        assert_eq!(daily_update_window_days(None), (30, false));
        assert_eq!(daily_update_window_days(Some("1")), (1, false));
        assert_eq!(daily_update_window_days(Some("400")), (400, false));
        for value in ["0", "401", "-1", "bad"] {
            assert_eq!(daily_update_window_days(Some(value)), (30, true));
        }
        assert_eq!(update_window_days("W", Some("bad")), (400, false));
        assert_eq!(update_window_days("M", Some("bad")), (1200, false));
        assert_eq!(update_window_days("Y", Some("bad")), (4000, false));
    }


    #[tokio::test]
    async fn daily_window_walks_empty_prefix_even_when_calendar_calls_it_closed() {
        let root_dir = temp_data_root("p8-a2-closed-prefix");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        use_real_writer_ledger(&root);
        let mut entries: Vec<_> = crate::candle_expectations::tests::period_calendar(
            "20260816", "20260915",
        ).0.into_values().collect();
        // Synthetic holiday after the opening Sunday; all later open dates
        // have provider rows. This is a complete normal 30-day update window.
        for entry in &mut entries {
            if entry.date == "20260817" {
                entry.state = crate::data_integrity_ledger::CalendarState::ConfirmedClosed;
            }
        }
        let rows: Vec<_> = entries.iter()
            .filter(|e| e.market == "kr" && e.venue == "krx" && e.state.is_open())
            .map(|e| crate::candle_csv::Row::legacy(Candle::new(
                NaiveDate::parse_from_str(&e.date, "%Y%m%d").unwrap()
                    .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                10., 11., 9., 10., 1.,
            )))
            .collect();
        let expected = rows.len();
        let expected_values = rows.iter().map(|r| r.candle).collect::<Vec<_>>();
        std::fs::write(
            Path::new(&root).join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2, "generated_at":"2026-09-15T11:21:00Z", "entries":entries
            })).unwrap(),
        ).unwrap();
        let provider = provider(&root, rows).await;
        let now = DateTime::parse_from_rfc3339("2026-09-15T20:21:00+09:00")
            .unwrap().with_timezone(&Utc);
        collect_kis_fixture_at(&provider.state, "krx", "000001", "D",
            "2026-09-15", false, None, now, None).await.unwrap();
        let sent = provider.requests.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_daily_suffix_then_empty_prefix(&sent, "20260816", "20260915", "20260818");
        assert_eq!(sent[0]["returned_dates"][0], "20260818");
        assert_eq!(read_candles(&root, "krx", "D", "000001").len(), expected);
        assert_eq!(read_candles(&root, "krx", "D", "000001"), expected_values);
        drop(sent);
        provider.server.abort();
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn confirmed_today_fetches_and_merges_past_unverified_daily_rows() {
        use chrono::{Datelike as _, TimeZone as _};
        let root_dir = temp_data_root("daily-past-unverified-merge");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        // Keep the represented Friday inside the live 30-day D request window,
        // while choosing fixed weekday coordinates for the synthetic calendar.
        let current = Utc::now()
            .with_timezone(&crate::util::kst_offset())
            .date_naive();
        let back = (current.weekday().num_days_from_monday() + 7 - 4) % 7;
        let target = current - chrono::Duration::days(i64::from(back));
        let prior = target - chrono::Duration::days(1);
        let old = prior - chrono::Duration::days(1);
        let target_compact = target.format("%Y%m%d").to_string();
        let prior_compact = prior.format("%Y%m%d").to_string();
        let entries: Vec<_> = crate::candle_expectations::tests::period_calendar(
            &format!("{}0101", current.year() - 1),
            &format!("{}1231", current.year() + 1),
        )
        .0
        .into_values()
        .collect();
        let calendar_path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
        std::fs::write(
            calendar_path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2, "generated_at":Utc::now().to_rfc3339(), "entries":entries
            }))
            .unwrap(),
        )
        .unwrap();
        set_calendar_state(&root, &prior_compact, "unverified");
        let plan_now = crate::util::kst_offset()
            .from_local_datetime(&target.and_hms_opt(20, 21, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc);
        let boundary = crate::candle_due::BoundaryPlan::load(&root, "J", "krx", target, plan_now);
        assert!(boundary.due("D"));
        // write_master's task-planning stub is not a canonical M2 writer ledger.
        // The real merge path opens its own ledger from this isolated root.
        std::fs::remove_file(Path::new(&root).join("candle-ingestion/series-date-ledger.json"))
            .unwrap();
        let old_ts = old.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let prior_ts = prior.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let target_ts = target.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        merge_write(
            &root,
            "krx",
            "D",
            "000001",
            &[Candle::new(old_ts, 10.0, 11.0, 9.0, 10.0, 1.0)],
        )
        .await
        .unwrap();

        let provider = provider(
            &root,
            vec![
                crate::candle_csv::Row::legacy(Candle::new(prior_ts, 11.0, 12.0, 10.0, 11.0, 2.0)),
                crate::candle_csv::Row::legacy(Candle::new(target_ts, 12.0, 13.0, 11.0, 12.0, 3.0)),
            ],
        )
        .await;
        collect_kis_fixture_at(
            &provider.state,
            "krx",
            "000001",
            "D",
            &target.to_string(),
            false,
            None,
            plan_now,
            None,
        )
        .await
        .unwrap();
        let sent = provider.requests.lock().unwrap();
        let from = (target - chrono::Duration::days(30)).format("%Y%m%d").to_string();
        assert_daily_suffix_then_empty_prefix(&sent, &from, &target_compact, &prior_compact);
        drop(sent);
        let rows = read_candles(&root, "krx", "D", "000001");
        assert_eq!(
            rows.iter().map(|row| row.ts).collect::<Vec<_>>(),
            vec![old_ts, prior_ts, target_ts]
        );
        assert_eq!(
            rows.iter().map(|row| row.close).collect::<Vec<_>>(),
            vec![10.0, 11.0, 12.0]
        );
        provider.server.abort();
        let _ = std::fs::remove_dir_all(root);
    }


    #[tokio::test]
    async fn closed_calendar_does_not_suppress_requested_daily_tasks() {
        let root_dir = temp_data_root("n7g-holiday");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        cal0h_periods::seed_past_stored(&root, &["000001", "000002"], fixture_now());
        let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
        let mut calendar: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for entry in calendar["entries"].as_array_mut().unwrap() {
            if entry["venue"] == "krx" && entry["date"] == "20260904" {
                entry["state"] = serde_json::json!("confirmed_closed");
            }
        }
        std::fs::write(&path, serde_json::to_vec(&calendar).unwrap()).unwrap();
        // D catch-up for 09-03 is covered by CAL-0c tests; here it already ran.
        seed_daily_settled(&root, "krx", "2026-09-03");
        let mut executor = FixtureExecutor::default();
        let p = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into(), "W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000002:D:kis", "krx:000001:W:kis", "krx:000002:W:kis"]);
        assert!(p.coverage_complete);
        assert_eq!(p.denominator.as_ref().unwrap().coordinates_count, 4);
        assert_eq!(
            p.denominator.as_ref().unwrap().listing_validity_hash.len(),
            64
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn due_campaign_resume_keeps_frozen_membership_and_all_hashes() {
        let root_dir = temp_data_root("n7g-denominator");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        let mut checkpoint = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        let frozen = serde_json::to_value(&checkpoint.denominator).unwrap();
        checkpoint.running = true;
        checkpoint.done = 1;
        checkpoint.next_key = "krx:000002:D".into();
        checkpoint.execution_counts.insert("settled".into(), 1);
        checkpoint.coverage_counts.clear();
        checkpoint.coverage_counts.insert("complete_kis".into(), 1);
        checkpoint.coordinates.retain(|_, c| c.symbol == "000001");
        apply_scope_block(&mut checkpoint, PlannedScopeBlock {
            scope: "boundary:krx:D".into(), reason: "boundary_wait_calendar:legacy".into(), proof_ids: vec![],
        }, "warning", &fixture_now().to_rfc3339());
        checkpoint.calendar_wait.insert("krx".into(), CalendarWait { since_target_date:"2026-09-04".into(), open_days:3 });
        save_update_progress(&root, &checkpoint).unwrap();
        // This changes both the current catalog and N1 eligibility snapshot.
        write_master(&root, &["000001", "999999"]);
        executor.calls.clear();
        let p = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, ["krx:000002:D:kis"]);
        assert_eq!(serde_json::to_value(&p.denominator).unwrap(), frozen);
        assert_eq!(p.total, 2);
        assert!(p.coverage_complete);
        assert!(p.calendar_wait.is_empty() && p.scope_blocks.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    // Opus r2 B3: several held coordinates must not each consume a retry slot
    // or a 60-second wait, nor produce coordinate errors or a failure summary.
    #[tokio::test(start_paused = true)]
    async fn p5f4_label_unverified_campaign_settles_without_retry_wait_or_failure() {
        let root_dir = temp_data_root("p5f4-label-hold");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        for code in ["000001", "000002"] {
            executor.push(
                &format!("krx:{code}:1m"), UpdateProvider::Kis,
                Err(fixture_error(UpdateErrorKind::Deterministic, "label_unverified", "라벨 미확인 보류")),
            );
        }
        let mut timing = fixture_timing();
        timing.deterministic_retry = std::time::Duration::from_secs(60);
        let started = tokio::time::Instant::now();
        let mut progress = run_update_with_executor(
            &root, vec!["krx".into()], vec!["1m".into()], 0,
            fixture_now(), timing, &mut executor,
        ).await.unwrap();
        assert_eq!(started.elapsed(), std::time::Duration::ZERO, "no retry sleep");
        assert_eq!(executor.calls, ["krx:000001:1m:kis", "krx:000002:1m:kis"]);
        assert_eq!(progress.done, 2);
        assert!(progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert_eq!(progress.unresolved_count, 2);
        assert_eq!(progress.errors, 0);
        assert_eq!(progress.isolated_count, 0);
        assert!(progress.failures.is_empty());
        assert_eq!(progress.fallback_counts.get("kis_failed").copied().unwrap_or(0), 0);
        for state in progress.coordinates.values() {
            assert_eq!(state.kis_attempts, 1);
            assert_eq!(state.execution_state, UpdateExecutionState::Settled);
            assert_eq!(state.coverage_state, UpdateCoverageState::MissingRetryable);
            assert_eq!(state.last_error_class, "label_unverified");
            assert!(state.last_error.contains("라벨 미확인 보류"));
            assert!(state.next_retry_at.is_none());
            assert!(state.resolved_at.is_none());
        }
        // The parallel updater projects the merged coordinate records through
        // the same summary; repeated projection must not inflate the hold count.
        let tasks = vec![task("krx:000001:1m"), task("krx:000002:1m")];
        parallel_update::project(&mut progress, &tasks);
        record_summary_alert(&mut progress, &fixture_now().to_rfc3339());
        assert_eq!(progress.alerts.len(), 1);
        let alert = progress.alerts.values().next().unwrap();
        assert_eq!(alert.severity, "warning");
        assert_eq!(alert.error_class, "label_unverified");
        assert_eq!(alert.coordinate, format!("campaign:{}", progress.campaign_id));
        assert_eq!(alert.count, 2);
        assert!(progress.summary_alert.is_none());
        println!("B3: coordinates=2 kis_calls={} retries=0 wait_ms={} alerts={} warning_count={} failures={} kis_failed=0",
            executor.calls.len(), started.elapsed().as_millis(), progress.alerts.len(), alert.count, progress.failures.len());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// N7-C acceptance: the measured bad W coordinate is isolated, confirmed once,
    /// supplemented through KIS, and the two surrounding coordinates still settle.
    #[tokio::test]
    async fn contaminated_coordinate_isolated_then_kis_supplemented_without_stopping_universe() {
        let root_dir = temp_data_root("n7c-contaminated");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "012170", "999999"]);
        let mut executor = FixtureExecutor::default();
        let dirty = fixture_error(
            UpdateErrorKind::Deterministic,
            "nonpositive_price",
            "candle integrity rejected NonpositivePrice",
        );
        executor.push("krx:012170:W", UpdateProvider::Kis, Err(dirty));
        executor.push(
            "krx:012170:W",
            UpdateProvider::Kis,
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec!["kis-response-proof".to_string()],
            }),
        );

        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["W".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("campaign");

        assert_eq!(progress.done, 3);
        assert_eq!(progress.settled_count, 3);
        assert!(progress.execution_settled);
        assert!(progress.coverage_complete);
        assert_eq!(progress.unresolved_count, 0);
        assert_eq!(progress.isolated_count, 1);
        assert_eq!(
            progress
                .coverage_counts
                .get("complete_ls")
                .copied()
                .unwrap_or(0),
            0
        );
        assert_eq!(progress.coverage_counts["complete_kis"], 3);
        let isolated = progress
            .coordinates
            .values()
            .find(|c| c.symbol == "012170")
            .expect("isolation");
        assert_eq!(isolated.symbol, "012170");
        assert_eq!(isolated.execution_state, UpdateExecutionState::Settled);
        assert_eq!(isolated.coverage_state, UpdateCoverageState::CompleteKis);
        assert!(executor.calls.contains(&"krx:999999:W:kis".to_string()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn generation_busy_retries_then_isolates_only_exhausted_coordinate() {
        let root_dir = temp_data_root("generation-busy-campaign");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002", "000003", "000004"]);
        let mut executor = FixtureExecutor::default();
        executor.busy_coordinates.insert("krx:000002:W".into(), 1);
        executor.busy_coordinates.insert("krx:000003:W".into(), 4);

        let progress = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("busy coordinate must not abort campaign");

        assert_eq!(progress.done, 4);
        assert_eq!(progress.settled_count, 4);
        assert!(progress.execution_settled);
        assert!(progress.retry_pending);
        assert!(!progress.coverage_complete);
        assert_eq!(executor.admission_calls["krx:000002:W"], 2);
        assert_eq!(executor.admission_calls["krx:000003:W"], 4);
        assert!(executor.calls.contains(&"krx:000004:W:kis".to_string()));
        assert!(!executor.calls.contains(&"krx:000003:W:kis".to_string()));
        let busy = progress
            .coordinates
            .values()
            .find(|state| state.symbol == "000003")
            .expect("busy coordinate recorded");
        assert_eq!(busy.execution_state, UpdateExecutionState::Settled);
        assert_eq!(busy.coverage_state, UpdateCoverageState::MissingRetryable);
        assert_eq!(busy.last_error_class, "generation_busy");
        assert_eq!(busy.ls_attempts, 0);
        assert_eq!(progress.failures["krx:000003:W"].attempts, 1);
        assert_eq!(progress.coverage_counts["missing_retryable"], 1);
        let checkpoint = current_update_progress(&root);
        assert_eq!(checkpoint.done, progress.done);
        assert_eq!(checkpoint.settled_count, progress.settled_count);
        assert_eq!(checkpoint.coordinates.len(), progress.coordinates.len());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn generation_busy_from_coordinate_commit_does_not_trigger_provider_fallback() {
        let root_dir = temp_data_root("generation-busy-commit");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        executor.push(
            "krx:000001:W",
            UpdateProvider::Kis,
            Err(fixture_error(
                UpdateErrorKind::GenerationBusy,
                "generation_busy",
                "GenerationBusy: publication metadata busy",
            )),
        );

        let progress = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("busy coordinate must not abort campaign");

        assert_eq!(progress.done, 2);
        assert!(progress.retry_pending);
        assert_eq!(executor.calls, ["krx:000001:W:kis", "krx:000002:W:kis"]);
        let busy = progress
            .coordinates
            .values()
            .find(|state| state.symbol == "000001")
            .expect("commit contention recorded");
        assert_eq!(busy.ls_attempts, 0);
        assert_eq!(busy.kis_attempts, 1);
        assert_eq!(busy.coverage_state, UpdateCoverageState::MissingRetryable);
        assert_eq!(current_update_progress(&root).done, 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn generation_busy_daily_gap_is_retried_once_in_next_campaign() {
        let root_dir = temp_data_root("generation-busy-daily-catch-up");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002", "000003"]);
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-05T07:10:30Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut executor = FixtureExecutor::default();
        executor.busy_coordinates.insert("krx:000002:D".into(), 4);
        let first = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            now,
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_eq!(first.done, 3);
        assert_eq!(
            first.daily_coverage["krx:D"].pending,
            BTreeSet::from(["000002".into()])
        );
        assert_eq!(
            current_update_progress(&root).daily_coverage["krx:D"].pending,
            BTreeSet::from(["000002".into()])
        );
        executor.calls.clear();
        let second = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            now,
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000002:D:kis", "krx:000003:D:kis"]);
        assert_eq!(second.total, 3);
        assert!(second.daily_coverage["krx:D"].pending.is_empty());
        assert!(second.coverage_complete);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn repeated_generation_busy_does_not_exhaust_daily_target() {
        let root_dir = temp_data_root("generation-busy-daily-not-exhausted");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-05T07:10:30Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut executor = FixtureExecutor::default();

        for round in 1..=DAILY_TARGET_MAX_MISSES {
            executor.busy_coordinates.insert("krx:000002:D".into(), 4);
            executor.calls.clear();
            let progress = run_update_with_executor(
                &root,
                vec!["krx".into()],
                vec!["D".into()],
                0,
                now,
                fixture_timing(),
                &mut executor,
            )
            .await
            .unwrap();
            let coverage = &progress.daily_coverage["krx:D"];
            assert_eq!(coverage.pending, BTreeSet::from(["000002".into()]));
            assert!(coverage.exhausted.is_empty(), "round {round}");
            assert!(!coverage.misses.contains_key("000002"), "round {round}");
            let busy = progress
                .coordinates
                .values()
                .find(|state| state.symbol == "000002")
                .unwrap();
            assert_eq!(busy.coverage_state, UpdateCoverageState::MissingRetryable);
            assert_eq!(busy.last_error_class, "generation_busy");
            assert_eq!(busy.source, "");
            assert_eq!(busy.ls_attempts, 0);
            assert_eq!(executor.calls, ["krx:000001:D:kis"], "round {round}");
        }

        executor.calls.clear();
        let recovered = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            now,
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000002:D:kis"]);
        assert_eq!(recovered.total, 2);
        assert!(recovered.daily_coverage["krx:D"].pending.is_empty());
        assert!(recovered.daily_coverage["krx:D"].exhausted.is_empty());
        assert!(recovered.coverage_complete);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn storage_failure_still_aborts_without_advancing_checkpoint() {
        let root_dir = temp_data_root("storage-failure-campaign");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        executor
            .storage_failure_coordinates
            .insert("krx:000001:W".into());
        let error = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect_err("real storage failure must abort");
        assert!(error.to_string().contains("disk unavailable"));
        assert!(executor.calls.is_empty());
        let checkpoint = current_update_progress(&root);
        assert_eq!(checkpoint.done, 0);
        assert_eq!(checkpoint.next_key, "krx:000001:W");
        assert!(checkpoint.running);
        let _ = std::fs::remove_dir_all(root);
    }

    /// C3(PLAN-v0.3 §3.3): 작업 집합 = 수집 대상 실효 집합(`universe_proof_id` = 그 해시).
    /// 진행 중 캠페인에서 뺀 종목은 동결 계획·분모를 바꾸지 않고 레그 직전에
    /// `target_removed` 로 정산된다(공급자 호출 없음).
    #[tokio::test]
    async fn c3_removed_target_settles_at_leg_without_changing_the_frozen_plan() {
        let root_dir = temp_data_root("c3-leg-removed");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002", "000003"]);
        let kr = crate::collection_targets::Market::Kr;
        crate::collection_targets::add_symbols(&root, kr, &["000001".into(), "000002".into()]).unwrap();
        crate::collection_targets::set_mode(&root, kr, crate::collection_targets::Mode::List, |_| Ok(()))
            .unwrap();
        let mut first = FixtureExecutor::default();
        first.storage_failure_coordinates.insert("krx:000002:W".into());
        run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut first,
        )
        .await
        .expect_err("interrupted at 000002");
        let frozen = current_update_progress(&root);
        assert_eq!(frozen.total, 2, "목록 ∩ 마스터 = 000001·000002 (000003 은 대상 아님)");
        assert_eq!(
            frozen.universe_proof_id,
            crate::collection_targets::effective_set(&root, kr).unwrap().proof_id
        );
        assert_eq!(frozen.next_key, "krx:000002:W");

        crate::collection_targets::remove_symbol(&root, kr, "000002", |_| Ok(())).unwrap();
        let mut second = FixtureExecutor::default();
        let done = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut second,
        )
        .await
        .unwrap();
        assert!(second.calls.iter().all(|call| !call.contains("000002")), "{:?}", second.calls);
        assert_eq!(done.frozen_work_ref, frozen.frozen_work_ref, "동결 계획 불변");
        assert_eq!(
            serde_json::to_value(&done.denominator).unwrap(),
            serde_json::to_value(&frozen.denominator).unwrap(),
            "분모·해시 불변"
        );
        assert_eq!((done.done, done.total), (2, 2), "분모에 남는다");
        let removed = done
            .coordinates
            .values()
            .find(|state| state.symbol == "000002")
            .expect("removed coordinate settled");
        assert_eq!(removed.coverage_state, UpdateCoverageState::TargetRemoved);
        assert!(removed.proof_ids[0].starts_with("collection_targets:"));
        assert_eq!(done.coverage_counts.get("target_removed"), Some(&1));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn manual_retry_contention_keeps_its_existing_error_boundary() {
        let root_dir = temp_data_root("manual-generation-busy");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let task = task("krx:000001:D");
        let mut progress = UpdateProgress {
            campaign_id: "manual-busy".into(),
            target_date: "2026-09-04".into(),
            ..UpdateProgress::default()
        };
        let mut executor = FixtureExecutor::default();
        executor.busy_coordinates.insert(task.key.clone(), 4);
        let timing = UpdateTiming {
            manual: true,
            ..fixture_timing()
        };
        let error = run_one_update_task(
            &root,
            &mut progress,
            &task,
            &mut executor,
            &timing,
            std::time::Instant::now(),
        )
        .await
        .err()
        .expect("manual retry still reports a durable admission error");
        assert!(error.to_string().contains("GenerationBusy"));
        assert!(progress.coordinates.is_empty());
        assert!(executor.calls.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn bt164_kr_update_start_failure_status_and_actual_start_clear() {
        let root_dir = temp_data_root("bt164-kr-update-start");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        save_update_progress(&root, &UpdateProgress {
            last_error: Some("file-old-error".into()),
            ..UpdateProgress::default()
        })
        .unwrap();
        let path = update_progress_path(&root);
        let before = std::fs::read(&path).unwrap();
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        let state = fixture_engine(&root, None);
        let maintenance = crate::candle_store::collection_gate::maintenance(&root).unwrap();
        let mut executor = FixtureExecutor::default();
        let error = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("collectors_paused_or_maintenance"), "{error:#}");
        crate::backfill_util::record_memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
            "collector: other-lane-error",
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(std::fs::read(&path).unwrap(), before, "gate refusal must not write _update.json");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime);
        let axum::Json(status) =
            crate::store_routes::candle_update_status(axum::extract::State(state.clone())).await;
        assert!(
            status["last_error"].as_str().is_some_and(|reason| reason.contains("collector:")
                && reason.contains("collectors_paused_or_maintenance")),
            "{status}"
        );
        drop(maintenance);
        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert!(!executor.calls.is_empty(), "actual start processed a task: {progress:?}");
        let axum::Json(status) =
            crate::store_routes::candle_update_status(axum::extract::State(state)).await;
        assert!(status["last_error"].is_null(), "actual start must clear last_error: {status}");
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::UsUpdate,
            )
            .as_deref(),
            Some("collector: other-lane-error"),
            "KR admission success must not clear another lane"
        );
        crate::backfill_util::clear_memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn checkpoint_write_failure_still_aborts_before_provider_call() {
        let root_dir = temp_data_root("checkpoint-write-failure");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        std::fs::create_dir_all(update_progress_path(&root)).unwrap();
        let mut executor = FixtureExecutor::default();
        let error = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["W".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect_err("unwritable checkpoint must abort");
        assert!(format!("{error:#}").contains("_update.json"));
        assert!(executor.calls.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Missing master is a critical scope block and performs zero provider calls.
    #[tokio::test]
    async fn missing_master_blocks_universe_without_calls_or_completion() {
        let root_dir = temp_data_root("n7c-no-master");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("blocked campaign");
        assert!(executor.calls.is_empty());
        assert_eq!(
            progress.stopped_because,
            "scope_blocked(universe_unavailable)"
        );
        assert!(!progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert_eq!(
            progress.scope_blocks["universe:kr"].reason,
            "universe_unavailable"
        );
        assert!(progress
            .alerts
            .values()
            .any(|alert| alert.severity == "critical"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn malformed_and_zero_symbol_masters_are_unavailable() {
        for (label, body) in [
            ("malformed", b"not-json".as_slice()),
            ("empty", b"[]".as_slice()),
        ] {
            let root_dir = temp_data_root(label);
            let root = root_dir.as_str().to_owned();
            let _ledger_owner = crate::series_ledger_store::test_owner(&root);
            let path = Path::new(&root).join("shared/catalog/kr/symbols.json");
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir master");
            std::fs::write(path, body).expect("write fixture");
            assert!(load_symbols_checked(&root).is_err(), "{label} master");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    /// Missing NXT roster blocks only NXT. KRX still runs to the end, but the whole
    /// requested campaign cannot claim coverage completion.
    #[tokio::test]
    async fn missing_nxt_roster_blocks_only_nxt_while_krx_settles() {
        let root_dir = temp_data_root("n7c-no-nxt-roster");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string(), "nxt".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("partially blocked campaign");
        assert_eq!(progress.done, 2);
        assert!(executor.calls.iter().all(|call| call.starts_with("krx:")));
        assert_eq!(
            progress.scope_blocks["venue:nxt"].reason,
            "roster_unavailable"
        );
        assert!(!progress.execution_settled);
        assert!(!progress.coverage_complete);
        let _ = std::fs::remove_dir_all(root);
    }

    /// An open-day empty LS response is never converted to the existing row count.
    /// If KIS cannot resolve it, the coordinate settles missing and coverage stays false.
    #[tokio::test]
    async fn confirmed_open_empty_response_is_isolated_not_silent_success() {
        let root_dir = temp_data_root("n7c-empty-open");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let mut executor = FixtureExecutor::default();
        let empty = fixture_error(
            UpdateErrorKind::Deterministic,
            "provider_empty",
            "ls_no_data_without_proof: confirmed-open fixture",
        );
        executor.push("krx:000001:D", UpdateProvider::Kis, Err(empty.clone()));
        executor.push("krx:000001:D", UpdateProvider::Kis, Err(empty));
        executor.push(
            "krx:000001:D",
            UpdateProvider::Kis,
            Err(fixture_error(
                UpdateErrorKind::Deterministic,
                "provider_response_invalid",
                "KIS fixture missing output2",
            )),
        );
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("campaign");
        assert_eq!(progress.done, 1);
        assert!(progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert_eq!(progress.unresolved_count, 1);
        assert_eq!(progress.coverage_counts["missing_terminal"], 1);
        assert_eq!(progress.isolated_count, 1);
        let state = progress.coordinates.values().next().expect("isolation");
        assert_eq!(state.coverage_state, UpdateCoverageState::MissingTerminal);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn mk1_key_failure_keeps_campaign_running_with_healthy_peer() {
        let root_dir = temp_data_root("mk1-key-local");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        let error = classify_attempt_error(
            UpdateProvider::Kis,
            crate::ls_coordinator::CredentialUnavailable {
                all_eligible_unavailable: false,
            }
            .into(),
        );
        executor.push("krx:000001:D", UpdateProvider::Kis, Err(error));
        let progress = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_ne!(progress.stopped_because, "provider_breaker");
        assert!(executor.calls.iter().any(|v| v == "krx:000002:D:kis"));
        assert!(!executor.calls.iter().any(|v| v.ends_with(":ls")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn provider_global_failure_opens_breaker_without_mass_retry_or_fallback() {
        let root_dir = temp_data_root("n7c-breaker");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        executor.push(
            "krx:000001:D",
            UpdateProvider::Kis,
            Err(fixture_error(
                UpdateErrorKind::Global,
                "provider_global",
                "LS ingestion principal is unavailable",
            )),
        );
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("breaker campaign");
        assert_eq!(executor.calls, vec!["krx:000001:D:kis"]);
        assert_eq!(progress.done, 0);
        assert_eq!(progress.next_key, "krx:000001:D");
        assert_eq!(progress.stopped_because, "provider_breaker");
        assert!(!progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert_eq!(progress.unresolved_count, 2);
        assert_eq!(progress.breaker_retry_count, 1);
        assert!(progress.breaker_next_retry_at.is_some());
        assert!(progress.retry_pending);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn kis_transient_budget_is_coordinate_local_and_preserves_the_tail() {
        let root_dir = temp_data_root("n7c-kis-transient-local");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        let mut executor = FixtureExecutor::default();
        for _ in 0..3 {
            executor.push(
                "krx:000001:D",
                UpdateProvider::Kis,
                Err(fixture_error(
                    UpdateErrorKind::Transient,
                    "provider_transient",
                    "KIS status=503 fixture",
                )),
            );
        }
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("campaign continues after transient coordinate");
        assert_eq!(
            executor
                .calls
                .iter()
                .filter(|call| call.as_str() == "krx:000001:D:kis")
                .count(),
            3
        );
        assert!(executor
            .calls
            .iter()
            .any(|call| call.starts_with("krx:000002")));
        assert_ne!(progress.stopped_because, "provider_breaker");
        assert_eq!(progress.done, 2);
        assert!(progress.execution_settled);
        assert!(!progress.coverage_complete);
        let failed = progress
            .coordinates
            .values()
            .find(|state| state.symbol == "000001")
            .expect("failed coordinate");
        assert_eq!(failed.coverage_state, UpdateCoverageState::MissingRetryable);
        assert_eq!(failed.last_error_class, "provider_transient");
        assert!(!progress
            .alerts
            .values()
            .any(|alert| alert.error_class == "provider_global"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn expected_zero_tasks_without_evidence_cannot_finish() {
        let root_dir = temp_data_root("n7c-zero-unproved");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            Vec::new(),
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("blocked campaign");
        assert!(executor.calls.is_empty());
        assert_eq!(
            progress.scope_blocks["campaign:expected"].reason,
            "expected_tasks_unproved"
        );
        assert!(!progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert_ne!(progress.stopped_because, "settled_coverage_complete");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn retry_after_wins_only_when_later_than_fixed_schedule() {
        let timing = UpdateTiming {
            transient_retry: [
                std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(300),
            ],
            deterministic_retry: std::time::Duration::from_secs(60),
            throttle: std::time::Duration::ZERO,
            window: None,
            manual: false,
        };
        assert_eq!(
            retry_delay(&timing, UpdateErrorKind::Transient, 1, Some(120)).as_secs(),
            120
        );
        assert_eq!(
            retry_delay(&timing, UpdateErrorKind::Transient, 2, Some(120)).as_secs(),
            300
        );
        assert_eq!(
            retry_delay(&timing, UpdateErrorKind::Deterministic, 1, Some(90)).as_secs(),
            90
        );
    }

    #[test]
    fn coverage_stays_false_until_every_planned_coordinate_has_complete_data() {
        let mut progress = UpdateProgress {
            total: 3,
            done: 1,
            execution_counts: BTreeMap::from([("settled".to_string(), 1)]),
            coverage_counts: BTreeMap::from([("complete_ls".to_string(), 1)]),
            ..UpdateProgress::default()
        };
        recompute_update_totals(&mut progress);
        assert_eq!(progress.settled_count, 1);
        assert_eq!(progress.unresolved_count, 2);
        assert!(!progress.execution_settled);
        assert!(!progress.coverage_complete);

        progress.done = 3;
        progress.execution_counts.insert("settled".to_string(), 3);
        progress
            .coverage_counts
            .insert("complete_ls".to_string(), 3);
        recompute_update_totals(&mut progress);
        assert_eq!(progress.unresolved_count, 0);
        assert!(progress.execution_settled);
        assert!(progress.coverage_complete);
    }

    #[test]
    fn persisted_retry_deadline_survives_restart() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-05T07:10:00Z")
            .expect("now")
            .with_timezone(&Utc);
        assert_eq!(
            persisted_retry_remaining(Some("2026-09-05T07:11:00Z"), now).as_secs(),
            60
        );
        assert!(persisted_retry_remaining(Some("2026-09-05T07:09:00Z"), now).is_zero());
    }

    #[test]
    fn kis_business_failure_is_not_promoted_to_provider_global_by_gateway_status() {
        let deterministic = classify_attempt_error(
            UpdateProvider::Kis,
            anyhow!(
                "{}",
                r#"KIS FHKST03010100 status=503 body={"error":"invalid symbol (msg_cd=EGW00123, rt_cd=1)"}"#
            ),
        );
        assert_eq!(deterministic.kind, UpdateErrorKind::Deterministic);
        assert_eq!(deterministic.error_class, "provider_response_invalid");

        let transient = classify_attempt_error(
            UpdateProvider::Kis,
            anyhow!(
                "{}",
                r#"KIS FHKST03010100 status=503 body={"error":"HTTP 503"}"#
            ),
        );
        assert_eq!(transient.kind, UpdateErrorKind::Transient);
    }

    #[test]
    fn ledger_contention_is_typed_separately_from_real_storage_failure() {
        use crate::series_ledger_store::{ErrorKind, StoreError};
        let busy = classify_attempt_error(
            UpdateProvider::Kis,
            StoreError::new(ErrorKind::GenerationBusy, "parser occupied").into(),
        );
        assert_eq!(busy.kind, UpdateErrorKind::GenerationBusy);
        assert_eq!(busy.error_class, "generation_busy");
        let storage = classify_attempt_error(
            UpdateProvider::Kis,
            StoreError::new(ErrorKind::StorageUnavailable, "disk unavailable").into(),
        );
        assert_eq!(storage.kind, UpdateErrorKind::StorageUnavailable);
        assert_eq!(storage.error_class, "storage_pending");
    }

    #[tokio::test]
    async fn mk1_fix1_credential_unavailable_restart_preserves_retry_budget() {
        let root_dir = temp_data_root("mk1-fix1-resume");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let update_task = task("krx:000001:D");
        let mut checkpoint = UpdateProgress {
            running: true,
            campaign_id: "resume-ls-limit".to_string(),
            target_date: "2026-09-04".to_string(),
            periods: vec!["D".to_string()],
            venues: vec!["krx".to_string()],
            total: 1,
            next_key: update_task.key.clone(),
            started_at: fixture_now().to_rfc3339(),
            ..UpdateProgress::default()
        };
        let id = coordinate_id(&checkpoint, &update_task);
        checkpoint.coordinates.insert(
            id,
            UpdateCoordinateState {
                campaign_id: checkpoint.campaign_id.clone(),
                asset: "equity".to_string(),
                market: "kr".to_string(),
                venue: "krx".to_string(),
                symbol: "000001".to_string(),
                timeframe: "D".to_string(),
                bucket_id: "2026-09-04".to_string(),
                execution_state: UpdateExecutionState::LsRetryWait,
                coverage_state: UpdateCoverageState::Quarantined,
                ls_attempts: 2,
                source: "ls".to_string(),
                last_error_class: "credential_unavailable".to_string(),
                last_error: "credential unavailable".to_string(),
                proof_ids: vec!["ls-proof".to_string()],
                was_isolated: true,
                ..UpdateCoordinateState::default()
            },
        );
        let resumed = persisted_attempt_error(checkpoint.coordinates.values().next().unwrap());
        assert_eq!(resumed.kind, UpdateErrorKind::Transient);
        assert_eq!(resumed.error_class, "credential_unavailable");
        assert_eq!(kis_attempt_limit(resumed.kind), 3);
        let timing = UpdateTiming::production(&["krx".into()], 0);
        assert_eq!(
            retry_delay(&timing, resumed.kind, 2, None),
            timing.transient_retry[1]
        );
        save_update_progress(&root, &checkpoint).expect("checkpoint");

        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("resumed campaign");
        assert_eq!(executor.calls, vec!["krx:000001:D:kis"]);
        assert!(progress.execution_settled);
        assert!(progress.coverage_complete);
        assert_eq!(progress.coverage_counts["complete_kis"], 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn restart_at_ls_attempt_limit_falls_through_without_extra_ls_call() {
        let root_dir = temp_data_root("n7c-ls-resume-limit");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let update_task = task("krx:000001:D");
        let mut checkpoint = UpdateProgress {
            running: true,
            campaign_id: "resume-ls-limit".to_string(),
            target_date: "2026-09-04".to_string(),
            periods: vec!["D".to_string()],
            venues: vec!["krx".to_string()],
            total: 1,
            next_key: update_task.key.clone(),
            started_at: fixture_now().to_rfc3339(),
            ..UpdateProgress::default()
        };
        let id = coordinate_id(&checkpoint, &update_task);
        checkpoint.coordinates.insert(
            id,
            UpdateCoordinateState {
                campaign_id: checkpoint.campaign_id.clone(),
                asset: "equity".to_string(),
                market: "kr".to_string(),
                venue: "krx".to_string(),
                symbol: "000001".to_string(),
                timeframe: "D".to_string(),
                bucket_id: "2026-09-04".to_string(),
                execution_state: UpdateExecutionState::LsRetryWait,
                coverage_state: UpdateCoverageState::Quarantined,
                ls_attempts: 2,
                source: "ls".to_string(),
                last_error_class: "nonpositive_price".to_string(),
                last_error: "candle integrity rejected NonpositivePrice".to_string(),
                proof_ids: vec!["ls-proof".to_string()],
                was_isolated: true,
                ..UpdateCoordinateState::default()
            },
        );
        save_update_progress(&root, &checkpoint).expect("checkpoint");

        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("resumed campaign");
        assert_eq!(executor.calls, vec!["krx:000001:D:kis"]);
        assert!(progress.execution_settled);
        assert!(progress.coverage_complete);
        assert_eq!(progress.coverage_counts["complete_kis"], 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn restart_at_kis_attempt_limit_settles_transient_retryable_without_fourth_call() {
        let root_dir = temp_data_root("n7c-kis-resume-limit");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let update_task = task("krx:000001:D");
        let mut checkpoint = UpdateProgress {
            running: true,
            campaign_id: "resume-kis-limit".to_string(),
            target_date: "2026-09-04".to_string(),
            periods: vec!["D".to_string()],
            venues: vec!["krx".to_string()],
            total: 1,
            next_key: update_task.key.clone(),
            started_at: fixture_now().to_rfc3339(),
            ..UpdateProgress::default()
        };
        let id = coordinate_id(&checkpoint, &update_task);
        checkpoint.coordinates.insert(
            id,
            UpdateCoordinateState {
                campaign_id: checkpoint.campaign_id.clone(),
                asset: "equity".to_string(),
                market: "kr".to_string(),
                venue: "krx".to_string(),
                symbol: "000001".to_string(),
                timeframe: "D".to_string(),
                bucket_id: "2026-09-04".to_string(),
                execution_state: UpdateExecutionState::KisRetryWait,
                coverage_state: UpdateCoverageState::MissingRetryable,
                ls_attempts: 2,
                kis_attempts: 3,
                source: "kis".to_string(),
                last_error_class: "provider_transient".to_string(),
                last_error: "KIS HTTP 503".to_string(),
                proof_ids: vec!["kis-proof".to_string()],
                was_isolated: true,
                ..UpdateCoordinateState::default()
            },
        );
        save_update_progress(&root, &checkpoint).expect("checkpoint");

        let mut executor = FixtureExecutor::default();
        let progress = run_update_with_executor(
            &root,
            vec!["krx".to_string()],
            vec!["D".to_string()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .expect("resumed campaign");
        assert!(executor.calls.is_empty());
        assert_eq!(progress.done, 1);
        assert_ne!(progress.stopped_because, "provider_breaker");
        assert!(progress.execution_settled);
        assert!(!progress.coverage_complete);
        assert!(progress.retry_pending);
        assert_eq!(
            progress.coordinates.values().next().unwrap().coverage_state,
            UpdateCoverageState::MissingRetryable
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn kis_rows_pass_the_same_integrity_gate_and_never_overwrite_ls_timestamp() {
        let root_dir = temp_data_root("n7c-kis-merge");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let payload = serde_json::json!({"output2":[
            {"stck_bsop_date":"20260904","stck_oprc":"200","stck_hgpr":"220","stck_lwpr":"190","stck_clpr":"210","acml_vol":"20"},
            {"stck_bsop_date":"20260903","stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"10"}
        ]});
        let parsed = parse_kis_daily_rows(&payload).expect("KIS rows");
        assert!(crate::candle_integrity::violations(&parsed).is_empty());
        let existing = Candle::new(parsed[0].ts, 1.0, 2.0, 1.0, 2.0, 1.0);
        merge_write(&root, "krx", "D", "000001", &[existing])
            .await
            .expect("LS seed");
        merge_write_from_source(
            &root,
            "krx",
            "D",
            "000001",
            &parsed,
            "kis:FHKST03010100",
            true,
        )
        .await
        .expect("KIS missing-only merge");
        let stored = read_candles(&root, "krx", "D", "000001");
        assert_eq!(stored.len(), 2);
        assert_eq!(
            stored[0], existing,
            "KIS must not overwrite an LS timestamp"
        );
        assert_eq!(stored[1].close, 210.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn fresh_nxt_roster_builds_nxt_tasks_and_proof() {
        let root_dir = temp_data_root("n7c-fresh-roster");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001", "000002"]);
        write_nxt_roster(&root, "20260905", &["000002"]);
        let loaded = load_symbols_checked(&root).expect("master");
        let plan = update_tasks_at(
            &root,
            &loaded.symbols,
            &["nxt".to_string()],
            &["D".to_string()],
            NaiveDate::from_ymd_opt(2026, 9, 5).expect("date"),
        );
        assert!(plan.scope_blocks.is_empty());
        assert_eq!(plan.tasks.len(), 1);
        assert_eq!(plan.tasks[0].key, "nxt:000002:D");
        assert_eq!(plan.roster_proof_ids["nxt"].len(), 64);
        let _ = std::fs::remove_dir_all(root);
    }

    struct RecordingExecutor<'a> {
        root: &'a str,
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }
    impl UpdateExecutor for RecordingExecutor<'_> {
        fn fork(&self) -> Option<Self> {
            Some(Self { root: self.root, calls: self.calls.clone() })
        }
        fn execute<'a>(
            &'a mut self,
            task: &'a UpdateTask,
            provider: UpdateProvider,
            target_date: &'a str,
        ) -> Pin<Box<dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>> + Send + 'a>> {
            assert_eq!(provider, UpdateProvider::Kis);
            self.calls.lock().unwrap().push((task.key.clone(), target_date.to_string()));
            let root = self.root;
            Box::pin(async move {
                let date = NaiveDate::parse_from_str(target_date, "%Y-%m-%d")
                    .map_err(|error| classify_attempt_error(provider, error.into()))?;
                let ts = if minute_ncnt(&task.period).is_some() {
                    date.and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() - 9 * 3600
                } else {
                    date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
                };
                let row = Candle::new(ts, 100., 110., 90., 105., 1.);
                let count = merge_write(root, &task.venue, &task.period, &task.code, &[row])
                    .await
                    .map_err(|error| classify_attempt_error(provider, error))?;
                Ok(UpdateProviderSuccess::Complete { rows: count, proof_ids: vec![] })
            })
        }
    }

    #[tokio::test]
    async fn b26_kr_minute_carry_resumes_after_the_daily_family() {
        let root_dir = temp_data_root("b26-kr-carry-after-daily");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["005930"]);
        use_real_writer_ledger(&root);
        // Real writer history opens the listing ledger the campaign needs.
        let seed_day = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
        merge_write(&root, "krx", "D", "005930", &[Candle::new(
            seed_day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(), 1., 2., 0.9, 1.5, 1.,
        )]).await.unwrap();
        merge_write(&root, "krx", "1m", "005930", &[Candle::new(
            seed_day.and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() - 9 * 3600, 1., 2., 0.9, 1.5, 1.,
        )]).await.unwrap();
        // A previous campaign retired this minute coordinate while collection was OFF.
        let previous_task = task("krx:005930:1m");
        let mut previous = UpdateProgress {
            campaign_id: "retired-campaign".into(),
            target_date: "2026-09-03".into(),
            periods: vec!["D".into(), "1m".into()],
            venues: vec!["krx".into()],
            stopped_because: "settled_with_gaps".into(),
            ..Default::default()
        };
        previous.coordinates.insert(
            coordinate_id(&previous, &previous_task),
            UpdateCoordinateState {
                campaign_id: previous.campaign_id.clone(),
                asset: "equity".into(),
                market: "kr".into(),
                venue: "krx".into(),
                symbol: "005930".into(),
                timeframe: "1m".into(),
                bucket_id: previous.target_date.clone(),
                execution_state: UpdateExecutionState::Settled,
                minute_policy_execution: Some(UpdateExecutionState::Settled),
                kis_pages: Some(kis_pages::Journal::new("1m", "20260903", "20260903").unwrap()),
                ..Default::default()
            },
        );
        save_update_progress(&root, &previous).unwrap();

        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut executor = RecordingExecutor { root: &root, calls: calls.clone() };
        run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into(), "1m".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();

        let observed = calls.lock().unwrap().clone();
        assert_eq!(observed[0].0, "krx:005930:D", "daily family must be sent before the minute lane");
        let carry = observed.iter().position(|(key, target)| {
            key == "krx:005930:1m" && target == "2026-09-03"
        }).expect("retired minute resumes at its original date");
        assert!(carry > 0, "retired minute must not run before the daily family: {observed:?}");
        assert_eq!(
            std::fs::read_dir(store_dir(&root).join("minute-carry")).unwrap().count(),
            0,
            "completed carry file is removed"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn bt121_minute_cap_reached_preserves_cursor_across_runs_instead_of_restarting() {
        use serde_json::json;
        let root_dir = temp_data_root("b26-minute-backfill-cap");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["005930"]);
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let seen = Arc::new(Mutex::new(Vec::<BTreeMap<String, String>>::new()));
        let captured = seen.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-equity/005930",
            axum::routing::get(move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let captured = captured.clone();
                async move {
                    captured.lock().unwrap().push(query);
                    (axum::http::StatusCode::BAD_GATEWAY,
                     axum::Json(json!({"error": "fixture failure"})))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(&root, None, &url);
        let update_task = task("krx:005930:1m");
        let today = crate::util::today_kst_date().to_string();
        let mut checkpoint = UpdateProgress { target_date: today.clone(), ..Default::default() };
        let mut journal = kis_pages::Journal::new("1m", FLOOR_DATE, &today.replace('-', "")).unwrap();
        journal.calls = kis_pages::COORDINATE_CAP;
        // A walk that already went ten days deeper than the recent end.
        for ts in [&mut journal.cursor.window_start, &mut journal.cursor.window_end, &mut journal.cursor.inner_end] {
            *ts -= 10 * 86_400;
        }
        let deep_cursor = journal.cursor.clone();
        checkpoint.coordinates.insert(
            coordinate_id(&checkpoint, &update_task),
            UpdateCoordinateState {
                venue: "krx".into(),
                symbol: "005930".into(),
                timeframe: "1m".into(),
                bucket_id: today.clone(),
                kis_pages: Some(journal),
                ..Default::default()
            },
        );
        let path = store_dir(&root).join("minute-backfill")
            .join(format!("{}.json", crate::util::sha256_hex(update_task.key.as_bytes())));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_vec(&checkpoint).unwrap()).unwrap();

        let error = backfill_symbol_period(&state, "krx", "005930", "1m").await.unwrap_err();
        assert!(error.to_string().contains("cap_reached"), "{error:#}");
        assert!(path.exists(), "the cap must not discard the walk's cursor");
        assert!(seen.lock().unwrap().is_empty(), "the cap is decided before any send");

        let _ = backfill_symbol_period(&state, "krx", "005930", "1m").await.unwrap_err();
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1, "the next backfill gets a fresh run budget and sends");
        assert_eq!(requests[0]["to"], deep_cursor.date(deep_cursor.inner_end),
            "it resumes at the preserved depth, not at the recent end");
        assert_eq!(requests[0]["from"], deep_cursor.date(deep_cursor.window_start));
        let kept: UpdateProgress = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let journal = kept.coordinates.values().next().unwrap().kis_pages.as_ref().unwrap();
        assert_eq!(journal.cursor.inner_end, deep_cursor.inner_end);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn bt28_non_minute_backfill_never_touches_the_campaign_update_json() {
        use serde_json::json;
        let root_dir = temp_data_root("bt28-backfill-update-json");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["005930"]);
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let seen = Arc::new(Mutex::new(0usize));
        let captured = seen.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-equity/005930",
            axum::routing::get(move || {
                let captured = captured.clone();
                async move {
                    *captured.lock().unwrap() += 1;
                    (axum::http::StatusCode::BAD_GATEWAY,
                     axum::Json(json!({"error": "fixture failure"})))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(&root, None, &url);
        let update_json = update_progress_path(&root);
        std::fs::create_dir_all(update_json.parent().unwrap()).unwrap();
        let original = serde_json::to_vec(&json!({
            "campaign_id": "kr-campaign-1",
            "frozen_work_ref": "frozen-ref",
            "denominator": null,
            "coordinates": {"campaign:equity:kr:krx:000001:D:2026-12-10": {}},
        })).unwrap();
        std::fs::write(&update_json, &original).unwrap();

        for period in ["M", "D"] {
            let _ = backfill_symbol_period(&state, "krx", "005930", period).await;
            assert_eq!(std::fs::read(&update_json).unwrap(), original, "{period} backfill rewrote _update.json");
        }
        assert!(*seen.lock().unwrap() >= 1, "the backfill must actually have reached the provider");
        let leftovers = store_dir(&root).join("kis-backfill");
        assert!(!leftovers.exists() || std::fs::read_dir(leftovers).unwrap().count() == 0);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod live_leg_tests {
    use super::*;

    fn kst(y: i32, m: u32, d: u32, hh: u32, mi: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|nd| nd.and_hms_opt(hh, mi, 0))
            .expect("kst")
    }

    /// 일봉 계열 ts 규약 = 그 날짜의 UTC 자정.
    fn day_ts(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|nd| nd.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc().timestamp())
            .expect("ts")
    }

    /// 분봉 ts 규약 = 절대 시각(KST 벽시계 → epoch).
    fn minute_ts(y: i32, m: u32, d: u32, hh: u32, mi: u32) -> i64 {
        crate::candle::kst_naive_to_epoch(kst(y, m, d, hh, mi))
    }

    /// **회귀 고정: 오늘 봉이 존재할 수 없는 구간엔 LS 일봉 콜이 0이다.**
    /// (2026-08-15 토 / 2026-08-17 월 = 실측 당시의 요일)
    #[test]
    fn daily_live_leg_is_skipped_when_today_cannot_have_a_bar() {
        // 주말: D 버킷은 "오늘 하루"인데 그 하루에 체결이 없다.
        assert!(!daily_live_leg_needed(
            Some(day_ts(2026, 8, 14)),
            "D",
            "unified",
            kst(2026, 8, 15, 12, 0)
        ));
        // 장전(통합 첫 체결 08:00 KST 전).
        assert!(!daily_live_leg_needed(
            Some(day_ts(2026, 8, 14)),
            "D",
            "unified",
            kst(2026, 8, 17, 0, 17)
        ));
        // KRX 축은 08:30 이 첫 체결 창이라 08:10 도 아직 이르다.
        assert!(!daily_live_leg_needed(
            Some(day_ts(2026, 8, 14)),
            "D",
            "krx",
            kst(2026, 8, 17, 8, 10)
        ));
        // 스토어가 비어 있어도 판정은 같다(없는 봉을 부르지 않는다).
        assert!(!daily_live_leg_needed(
            None,
            "D",
            "unified",
            kst(2026, 8, 15, 12, 0)
        ));
        // 장중이면 부른다 — 이게 설계 의도의 "오늘치만 LS".
        assert!(daily_live_leg_needed(
            Some(day_ts(2026, 8, 14)),
            "D",
            "unified",
            kst(2026, 8, 17, 10, 0)
        ));
    }

    /// 스토어가 오늘 확정봉을 이미 갖고 있으면 LS 를 부르지 않는다.
    /// krx 정산 20:10(KRX 애프터 종료 후) / unified 정산 20:30(= NXT 애프터 종료 후).
    #[test]
    fn daily_live_leg_is_skipped_once_the_store_holds_today_settled() {
        let today = Some(day_ts(2026, 8, 17));
        // krx 17:00 — KRX 애프터마켓(16:00~20:00) 중이라 오늘 봉은 형성 중 → 부른다.
        assert!(daily_live_leg_needed(
            today,
            "D",
            "krx",
            kst(2026, 8, 17, 17, 0)
        ));
        // 경계: 20:09 는 아직 형성 중, 20:10 부터 확정(갱신기가 오늘 확정봉을 넣는 시각).
        assert!(daily_live_leg_needed(
            today,
            "D",
            "krx",
            kst(2026, 8, 17, 20, 9)
        ));
        assert!(!daily_live_leg_needed(
            today,
            "D",
            "krx",
            kst(2026, 8, 17, 20, 10)
        ));
        // 같은 시각 unified 는 NXT 애프터(~20:00)가 남아 아직 미확정 → 부른다.
        assert!(daily_live_leg_needed(
            today,
            "D",
            "unified",
            kst(2026, 8, 17, 17, 0)
        ));
        // 21:00 이면 통합도 확정.
        assert!(!daily_live_leg_needed(
            today,
            "D",
            "unified",
            kst(2026, 8, 17, 21, 0)
        ));
        // 장중 오늘 부분봉이 스토어에 있어도(수동 백필) 아직 미확정이라 부른다.
        assert!(daily_live_leg_needed(
            today,
            "D",
            "krx",
            kst(2026, 8, 17, 11, 0)
        ));
    }

    /// W/M/Y 는 주말·장전 규칙을 쓰지 않는다 — 진행 중인 버킷이 지난 거래일들을
    /// 담고 있고, 스토어는 W 를 금요일에, M 을 월말에만 적재하기 때문이다.
    #[test]
    fn weekly_and_monthly_buckets_keep_their_live_leg_outside_hours() {
        // 토요일에 보는 이번 주 주봉: 금요일(2026-08-14) 확정봉이 스토어에 있으면 끝.
        assert!(!daily_live_leg_needed(
            Some(day_ts(2026, 8, 14)),
            "W",
            "krx",
            kst(2026, 8, 15, 12, 0)
        ));
        // 같은 토요일의 월봉: 스토어 마지막이 지난달이면 진행 중인 8월 버킷을 받아야 한다.
        assert!(daily_live_leg_needed(
            Some(day_ts(2026, 7, 31)),
            "M",
            "krx",
            kst(2026, 8, 15, 12, 0)
        ));
    }

    /// **회귀 고정: 휴장/장전에 분봉 t8452 를 쏘지 않는다.**
    /// 실측 15표본 전부 `minute_live_bars=0` 인데도 p50 1.999초를 냈다.
    #[test]
    fn minute_live_leg_is_skipped_outside_the_session() {
        let yesterday = Some(minute_ts(2026, 8, 14, 15, 30));
        assert!(!minute_live_leg_needed(
            yesterday,
            "krx",
            kst(2026, 8, 15, 12, 0)
        )); // 토요일
        assert!(!minute_live_leg_needed(
            yesterday,
            "unified",
            kst(2026, 8, 17, 0, 17)
        )); // 장전
        assert!(minute_live_leg_needed(
            yesterday,
            "krx",
            kst(2026, 8, 17, 10, 0)
        )); // 장중
    }

    /// 마감 후 스토어가 오늘을 덮으면(krx 20:10 / nxt·unified 20:30 갱신기) LS 를 끊는다.
    #[test]
    fn minute_live_leg_is_skipped_once_the_store_covers_today() {
        let today_close = Some(minute_ts(2026, 8, 17, 15, 30));
        // krx 17:00 은 KRX 애프터 중 — 아직 부른다.
        assert!(minute_live_leg_needed(
            today_close,
            "krx",
            kst(2026, 8, 17, 17, 0)
        ));
        assert!(!minute_live_leg_needed(
            today_close,
            "krx",
            kst(2026, 8, 17, 20, 10)
        ));
        // unified 는 20:30 정산 전이라 아직 부른다(NXT 애프터가 돌고 있다).
        assert!(minute_live_leg_needed(
            today_close,
            "unified",
            kst(2026, 8, 17, 17, 0)
        ));
        // 정산 시각이 지났는데 스토어가 아직 어제까지면 부른다(갱신기 실패 대비).
        assert!(minute_live_leg_needed(
            Some(minute_ts(2026, 8, 14, 15, 30)),
            "krx",
            kst(2026, 8, 17, 21, 0)
        ));
    }

    /// 닫힌 구간의 캐시 TTL 근거 — 다음 개장까지의 남은 시간.
    #[test]
    fn next_venue_open_skips_weekends() {
        // 토요일 12:00 → 월요일 08:00(통합) = 44시간.
        let d = until_next_venue_open("unified", kst(2026, 8, 15, 12, 0));
        assert_eq!(d.as_secs(), 44 * 3600);
        // 장중에는 세션이 열려 있다고 답해야 짧은 TTL 이 걸린다.
        assert!(venue_live_window_open("unified", kst(2026, 8, 17, 10, 0)));
        assert!(!venue_live_window_open("unified", kst(2026, 8, 15, 10, 0)));
        // KRX 애프터(16:00~20:00) 뒤 정산 20:10 까지 오늘 봉이 변할 수 있다.
        assert!(venue_live_window_open("krx", kst(2026, 8, 17, 17, 0)));
        assert!(venue_live_window_open("krx", kst(2026, 8, 17, 20, 9)));
        assert!(!venue_live_window_open("krx", kst(2026, 8, 17, 20, 10)));
    }
}

#[cfg(test)]
mod tail_read_tests {
    use super::*;

    fn write_rows(root: &str, venue: &str, period: &str, code: &str, rows: &[Candle]) {
        let path = csv_path(root, venue, period, code);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let mut buf = String::new();
        for c in rows {
            buf.push_str(&format!(
                "{},{},{},{},{},{}\n",
                c.ts, c.open, c.high, c.low, c.close, c.volume
            ));
        }
        std::fs::write(&path, buf).expect("write");
    }

    fn tmp_root(name: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("candle-tail-{name}"))
    }

    #[tokio::test]
    async fn delisted_exclusion_preserves_history_and_rejects_every_new_write() {
        let root_dir = tmp_root("delisted-exclusion");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let historical = Candle::new(1_782_691_200, 630.0, 750.0, 624.0, 624.0, 323_604.0);
        let post_delist = Candle::new(1_785_427_200, 798.0, 798.0, 435.0, 546.0, 9_794.0);
        write_rows(&root, "krx", "D", "008500", &[historical]);

        let count = merge_write(&root, "krx", "D", "008500", &[post_delist])
            .await
            .expect("excluded merge is a successful no-op");
        assert_eq!(count, 1);
        assert_eq!(read_candles(&root, "krx", "D", "008500"), vec![historical]);

        let symbols = vec![
            Symbol {
                code: "008500".to_string(),
                name: "일정실업".to_string(),
                market: "KOSPI".to_string(),
            },
            Symbol {
                code: "005930".to_string(),
                name: "삼성전자".to_string(),
                market: "KOSPI".to_string(),
            },
        ];
        let tasks = update_tasks(
            &root,
            &symbols,
            &["krx".to_string()],
            &["D".to_string(), "1m".to_string()],
        );
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().all(|task| task.code == "005930"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **회귀 고정: 꼬리 읽기 결과 == 전체 읽기의 마지막 N행.**
    /// 값이 어긋나면 차트가 조용히 다른 구간을 그린다 — 속도보다 이 등가성이 먼저다.
    /// 파일은 64KB 청크를 여러 번 넘기도록 충분히 크게 만든다.
    #[test]
    fn minute_tail_matches_the_last_rows_of_a_full_read() {
        let root_dir = tmp_root("minute");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let rows: Vec<Candle> = (0..40_000)
            .map(|i| {
                let ts = 1_780_000_000 + i as i64 * 60;
                Candle::new(ts, i as f64, i as f64 + 1.0, i as f64 - 1.0, i as f64, 10.0)
            })
            .collect();
        write_rows(&root, "krx", "1m", "000660", &rows);
        let full = read_candles(&root, "krx", "1m", "000660");
        assert_eq!(full.len(), 40_000);
        for n in [1usize, 500, 3_000, 20_000, 40_000, 60_000] {
            let tail = read_candles_tail(&root, "krx", "1m", "000660", n).expect("tail");
            let want = &full[full.len().saturating_sub(n)..];
            assert_eq!(tail.len(), want.len(), "n={n}");
            assert_eq!(
                tail.first().map(|c| c.ts),
                want.first().map(|c| c.ts),
                "n={n}"
            );
            assert_eq!(
                tail.last().map(|c| c.ts),
                want.last().map(|c| c.ts),
                "n={n}"
            );
            assert_eq!(tail, want, "n={n}");
        }
        // 3분봉은 1m 기반 집계도 같은 꼬리를 낸다.
        let agg_full = read_for_timeframe(&root, "krx", "000660", "3m");
        let agg_tail = read_for_timeframe_tail(&root, "krx", "000660", "3m", 1_000);
        assert_eq!(agg_tail, agg_full[agg_full.len() - 1_000..]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 일봉은 꼬리에서도 일자당 1행으로 접히고, 파일이 없으면 빈 시계열이다.
    #[test]
    fn daily_tail_collapses_by_day_and_tolerates_missing_files() {
        let root_dir = tmp_root("daily");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let day = |d: u32| {
            NaiveDate::from_ymd_opt(2026, 8, d)
                .and_then(|nd| nd.and_hms_opt(0, 0, 0))
                .map(|dt| dt.and_utc().timestamp())
                .expect("ts")
        };
        let rows = vec![
            Candle::new(day(10), 1.0, 1.0, 1.0, 1.0, 1.0),
            Candle::new(day(11), 2.0, 2.0, 2.0, 2.0, 1.0),
            // 과도기 KST-자정 스탬프(같은 달력일) — 전체 읽기와 똑같이 접혀야 한다.
            Candle::new(day(12) - 9 * 3600, 3.0, 3.0, 3.0, 3.0, 1.0),
            Candle::new(day(12), 4.0, 4.0, 4.0, 4.0, 1.0),
        ];
        write_rows(&root, "krx", "D", "000660", &rows);
        let tail = read_candles_tail(&root, "krx", "D", "000660", 4).expect("tail");
        assert_eq!(tail.len(), 3);
        assert_eq!(tail.last().map(|c| c.close), Some(4.0));
        // 없는 파일 = 빈 시계열(전체 읽기와 같은 답)이지 폴백 신호가 아니다.
        assert_eq!(
            read_candles_tail(&root, "nxt", "D", "999999", 10),
            Some(vec![])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// W/M/Y는 소스가 같은 논리 기간에 두 라벨을 보내더라도 마감에
    /// 가까운 라벨 하나만 저장한다. 2026-09-04 전수조사의 실제 패턴인
    /// 월요일 0거래 라벨 + 금요일 마감 라벨을 회귀 고정한다.
    #[tokio::test]
    async fn period_bucket_merge_keeps_only_the_latest_source_label() {
        let root_dir = tmp_root("period-bucket");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let day = |year, month, day| {
            NaiveDate::from_ymd_opt(year, month, day)
                .and_then(|nd| nd.and_hms_opt(0, 0, 0))
                .map(|dt| dt.and_utc().timestamp())
                .expect("ts")
        };
        let monday = Candle::new(day(2026, 8, 3), 100.0, 100.0, 100.0, 100.0, 0.0);
        let friday = Candle::new(day(2026, 8, 7), 101.0, 105.0, 99.0, 104.0, 12_345.0);
        let next_week = Candle::new(day(2026, 8, 10), 104.0, 106.0, 103.0, 105.0, 100.0);

        let count = merge_write(&root, "krx", "W", "001840", &[monday, friday, next_week])
            .await
            .expect("merge");
        assert_eq!(count, 2);
        let stored = read_candles(&root, "krx", "W", "001840");
        assert_eq!(stored, vec![friday, next_week]);

        // 같은 날이 아니라도 월·년 버킷이 같으면 느진 라벨이 승리한다.
        assert_eq!(collapse_daily_rows(vec![monday, friday], "M"), vec![friday]);
        assert_eq!(collapse_daily_rows(vec![monday, friday], "Y"), vec![friday]);
        // D는 서로 다른 거래일을 접지 않는다.
        assert_eq!(
            collapse_daily_rows(vec![monday, friday], "D"),
            vec![monday, friday]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ts 오름차순 전제가 깨진 파일은 **조용히 자르지 않고** 전체 읽기로 넘긴다.
    #[test]
    fn unsorted_file_falls_back_to_a_full_read() {
        let root_dir = tmp_root("unsorted");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let rows = vec![
            Candle::new(300, 1.0, 1.0, 1.0, 1.0, 1.0),
            Candle::new(100, 2.0, 2.0, 2.0, 2.0, 1.0),
            Candle::new(200, 3.0, 3.0, 3.0, 3.0, 1.0),
        ];
        write_rows(&root, "krx", "1m", "000001", &rows);
        assert_eq!(read_candles_tail(&root, "krx", "1m", "000001", 3), None);
        // 폴백 경로(read_for_timeframe_tail)는 정렬된 전체 결과를 준다.
        let out = read_for_timeframe_tail(&root, "krx", "000001", "1m", 3);
        assert_eq!(
            out.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![100, 200, 300]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_mismatch_ignores_today_and_catches_retro_edits() {
        let c = |ts, close| Candle::new(ts, close, close, close, close, 1.0);
        let existing = vec![c(100, 1000.0), c(200, 1010.0), c(300, 500.0)];
        // 오늘(ts>=300) 봉은 장중 갱신으로 달라져도 무시한다.
        assert!(overlap_close_mismatch(&existing, &[c(300, 999.0)], 300).is_none());
        // 확정 봉의 소급 수정은 잡는다 — 분할 소급이 이렇게 나타난다.
        let hit = overlap_close_mismatch(&existing, &[c(200, 20.2)], 300);
        assert_eq!(hit.map(|(ts, _, _)| ts), Some(200));
        // 같은 값은 통과.
        assert!(overlap_close_mismatch(&existing, &[c(200, 1010.0)], 300).is_none());
    }

    #[test]
    fn jump_scan_flags_only_beyond_price_limits() {
        let c = |ts, close| Candle::new(ts, close, close, close, close, 1.0);
        // ±30% 상하한가 안쪽은 정상.
        assert!(scan_corporate_event_jumps(&[c(1, 100.0), c(2, 129.0), c(3, 91.0)]).is_empty());
        // 감자 재상장(x8.96) 같은 점프는 잡는다.
        let jumps = scan_corporate_event_jumps(&[c(1, 518.0), c(2, 4640.0)]);
        assert_eq!(jumps.len(), 1);
        assert_eq!(jumps[0].0, 2);
    }

    /// 일봉 ts(그 날짜 UTC 자정)로 n 행짜리 연속 시계열을 만든다.
    fn day_series(start_day: i64, n: usize, close: f64) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let ts = (start_day + i as i64) * 86_400;
                Candle::new(ts, close, close, close, close, 1.0)
            })
            .collect()
    }

    /// **A5 회귀 고정: 부분 응답이 와도 기존 이력이 줄지 않는다.**
    ///
    /// incident 형상(기존 7,541행/1996년 시작 vs full 100행/2026-03 시작)은 깊이
    /// 커버와 행수 하한 **둘 다**에서 탈락해야 한다. 종전 가드
    /// `full.len() >= existing.len().min(bars.len())` 는 30일 창(≈21행)의 min 때문에
    /// 100 >= 21 로 통과했다 — 그 회귀가 이 테스트다.
    #[test]
    fn rebase_replace_rejects_partial_full_fetches() {
        // (a) incident 형상: 늦은 시작 + 절반 미만 → 불허.
        let existing = day_series(9_000, 7_541, 100.0);
        let partial = day_series(9_000 + 7_441, 100, 100.0);
        assert!(!rebase_replace_allowed(&existing, &partial));
        // (b) 재기준화: 같은 스팬·같은 행수·다른 종가 → 허용(정당한 교체를 막지 않는다).
        let rebased = day_series(9_000, 7_541, 50.0);
        assert!(rebase_replace_allowed(&existing, &rebased));
        // (c) 상폐 정리: 같은 첫 ts, 행 10% 감소 → 허용.
        let trimmed = day_series(9_000, 6_787, 100.0);
        assert!(rebase_replace_allowed(&existing, &trimmed));
        // (d) full 빈 벡터 → 불허.
        assert!(!rebase_replace_allowed(&existing, &[]));
        // (e) 기존이 빈 스토어(신규) → 허용.
        assert!(rebase_replace_allowed(&[], &partial));
        // (f) 첫 봉은 덮는데 행이 절반 미만(대량 소실) → 불허.
        let shallow_covering = day_series(8_999, 100, 100.0);
        assert!(!rebase_replace_allowed(&existing, &shallow_covering));
    }

    /// replace_write 의 **락 아래 최후 안전판** — 기존의 절반 미만으로 줄어드는
    /// 쓰기는 Err 이고 파일은 불변이다. 판정(rebase_replace_allowed)이 뚫려도
    /// 절단이 구조적으로 불가능해야 한다.
    #[tokio::test]
    async fn replace_write_refuses_to_shrink_below_half() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-replace-guard");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let existing = day_series(9_000, 7_541, 100.0);
        let entries = existing
            .iter()
            .map(|bar| {
                let date = chrono::DateTime::from_timestamp(bar.ts, 0)
                    .unwrap()
                    .format("%Y%m%d")
                    .to_string();
                serde_json::json!({
                    "market":"kr","venue":"krx","date":date,
                    "state":"confirmed_open","source":"test-fixture",
                    "proof":{
                        "proof_id":format!("test-replace:{date}"),
                        "kind":"test-fixture","provider_record_refs":[],
                        "raw_response_refs":[],"request_hashes":[],
                        "response_hashes":[],"end_proofs":[],
                        "source_refs":[],"source_row_hashes":[]
                    }
                })
            })
            .collect::<Vec<_>>();
        std::fs::write(
            dir.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2,"writer_revision":"","generated_at":"","entries":entries
            }))
            .unwrap(),
        )
        .unwrap();
        write_candles(&root, "krx", "D", "000440", &existing).unwrap();
        // 100행 교체 시도 → Err + 파일 불변.
        let partial = day_series(9_000 + 7_441, 100, 100.0);
        assert!(replace_write(&root, "krx", "D", "000440", &partial)
            .await
            .is_err());
        assert_eq!(read_candles(&root, "krx", "D", "000440").len(), 7_541);
        // 7,000행(절반 이상)은 정당한 정리로 보고 성공한다.
        let trimmed = day_series(9_000, 7_000, 100.0);
        assert_eq!(
            replace_write(&root, "krx", "D", "000440", &trimmed)
                .await
                .unwrap(),
            7_000
        );
        assert_eq!(read_candles(&root, "krx", "D", "000440").len(), 7_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 진행 보고 `done` 은 **이번 런 범위**로 스코프된다 — 범위 밖 누적 키를 심어도
    /// `done ≤ total` 이 성립해야 한다(2026-08-03 incident 의 done 15,402 > total
    /// 8,736 재발 방지).
    #[test]
    fn backfill_done_is_scoped_to_the_run_range() {
        let venues = vec!["krx".to_string(), "nxt".to_string()];
        let periods = vec!["1m".to_string()];
        let mut completed: HashSet<String> = HashSet::new();
        // 범위 안 2키 + 범위 밖(D/W 주기, 다른 venue) 3키.
        completed.insert("krx:000660:1m".into());
        completed.insert("nxt:000660:1m".into());
        completed.insert("krx:000660:D".into());
        completed.insert("krx:000660:W".into());
        completed.insert("unified:000660:1m".into());
        let legs: HashSet<String> = venues.iter()
            .flat_map(|venue| periods.iter().map(move |period| format!("{venue}:000660:{period}")))
            .collect();
        assert_eq!(scoped_done_count(&completed, &legs), 2);
        // 형식이 깨진 키는 범위 밖이다.
        completed.insert("garbage-key".into());
        assert_eq!(scoped_done_count(&completed, &legs), 2);
        let total = 4_368 * periods.len() * venues.len();
        assert!(scoped_done_count(&completed, &legs) <= total);
    }

    /* ── A1: NXT 로스터 게이트 ─────────────────────────────────────────── */

    fn roster_index(covers_to: &str, codes: &[&str]) -> RosterIndex {
        RosterIndex {
            covers_to: covers_to.to_string(),
            codes: codes.iter().map(|c| c.to_string()).collect(),
            current_codes: codes.iter().map(|c| c.to_string()).collect(),
        }
    }

    /// 명단 안/밖 판정과 **나이 강등**(covers_to 노후 → NoRoster = 게이트 오프).
    /// 아카이버가 죽어도 신규 편입 종목이 영구 axis_empty 로 오판되지 않는 상한이다.
    #[test]
    fn roster_verdict_lists_and_degrades_when_stale() {
        let idx = roster_index("20260814", &["000660", "000050"]);
        let today = NaiveDate::from_ymd_opt(2026, 8, 17).unwrap();
        assert_eq!(
            roster_verdict_at(&idx, "000660", today),
            NxtRosterVerdict::Listed
        );
        assert_eq!(
            roster_verdict_at(&idx, "000140", today),
            NxtRosterVerdict::NotListed {
                covers_to: "20260814".to_string(),
                age_days: 3
            }
        );
        // covers_to 가 MAX_AGE(7일)를 넘으면 명단 밖 코드도 단정하지 않는다.
        let stale_day = NaiveDate::from_ymd_opt(2026, 8, 25).unwrap();
        assert_eq!(
            roster_verdict_at(&idx, "000140", stale_day),
            NxtRosterVerdict::NoRoster
        );
        // covers_to 파싱 불가 → NoRoster(게이트 오프).
        let broken = roster_index("not-a-date", &["000660"]);
        assert_eq!(
            roster_verdict_at(&broken, "000660", today),
            NxtRosterVerdict::NoRoster
        );
    }

    /// 파일 계층: 로스터 부재 → NoRoster(기존 동작 유지), 정상 파일 → 명단 판정.
    /// 캐시는 경로 키라 temp-dir 간 전역 상태 공유가 없다.
    #[test]
    fn nxt_roster_verdict_reads_the_file_and_tolerates_absence() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-roster");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        // 파일 없음 → NoRoster.
        assert_eq!(
            nxt_roster_verdict(&root, "000660"),
            NxtRosterVerdict::NoRoster
        );
        // 오늘 날짜 covers_to 의 정상 로스터.
        let covers_to = crate::util::today_kst_date().format("%Y%m%d").to_string();
        let nxt_dir = store_dir(&root).join("nxt");
        std::fs::create_dir_all(&nxt_dir).unwrap();
        std::fs::write(
            nxt_dir.join("_roster.json"),
            format!(
                r#"{{"covers_to":"{covers_to}","count":1,"codes":{{"000660":{{"first":"20250304","last":"{covers_to}","days":1,"mkt":"KOSPI"}}}}}}"#
            ),
        )
        .unwrap();
        assert_eq!(
            nxt_roster_verdict(&root, "000660"),
            NxtRosterVerdict::Listed
        );
        match nxt_roster_verdict(&root, "000140") {
            NxtRosterVerdict::NotListed {
                covers_to: c,
                age_days,
            } => {
                assert_eq!(c, covers_to);
                assert!(age_days <= 1, "오늘자 로스터 나이는 0~1일");
            }
            other => panic!("명단 밖 코드는 NotListed 여야 한다: {other:?}"),
        }
        // 깨진 JSON → NoRoster(게이트 오프, 장애 아님).
        std::fs::write(nxt_dir.join("_roster.json"), "{broken").unwrap();
        assert_eq!(
            nxt_roster_verdict(&root, "000660"),
            NxtRosterVerdict::NoRoster
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nxt_incremental_plan_uses_only_current_roster_master_intersection() {
        let fixture_dir = crate::test_temp::TestTempDir::new("candle-nxt-current-roster");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let covers_to = crate::util::today_kst_date().format("%Y%m%d").to_string();
        let nxt_dir = store_dir(&root).join("nxt");
        std::fs::create_dir_all(&nxt_dir).unwrap();
        std::fs::write(
            nxt_dir.join("_roster.json"),
            format!(
                r#"{{"covers_to":"{covers_to}","count":3,"current_count":2,"codes":{{
                    "000001":{{"first":"20250304","last":"{covers_to}"}},
                    "000002":{{"first":"20250304","last":"20260831"}},
                    "999999":{{"first":"20250304","last":"{covers_to}"}}
                }}}}"#
            ),
        )
        .unwrap();
        // 000002 is a former NXT member with existing history; 999999 is a
        // current NXT member absent from the canonical KR master. Neither may
        // generate a new provider call.
        let history_dir = nxt_dir.join("D");
        std::fs::create_dir_all(&history_dir).unwrap();
        std::fs::write(history_dir.join("000002.csv"), "86400,1,1,1,1,1\n").unwrap();
        let symbols = vec![
            Symbol {
                code: "000001".into(),
                name: "current".into(),
                market: "KOSPI".into(),
            },
            Symbol {
                code: "000002".into(),
                name: "former".into(),
                market: "KOSPI".into(),
            },
        ];
        let tasks = update_tasks(&root, &symbols, &["nxt".into()], &["D".into(), "1m".into()]);
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().all(|task| task.code == "000001"));

        std::fs::remove_file(nxt_dir.join("_roster.json")).unwrap();
        assert!(update_tasks(&root, &symbols, &["nxt".into()], &["D".into()]).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn merge_write_dedupes_and_reads_back_sorted() {
        let fixture_dir = crate::test_temp::TestTempDir::new("candle-store-test");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        // 일봉 ts 는 그 날짜의 UTC 자정(86400 배수) 규약이다.
        let (d1, d2) = (86_400, 172_800);
        merge_write(
            &root,
            "krx",
            "D",
            "005930",
            &[Candle::new(d2, 2.0, 2.0, 2.0, 2.0, 2.0)],
        )
        .await
        .unwrap();
        // Out-of-order + duplicate ts (overwrites) merge cleanly.
        merge_write(
            &root,
            "krx",
            "D",
            "005930",
            &[
                Candle::new(d1, 1.0, 1.0, 1.0, 1.0, 1.0),
                Candle::new(d2, 9.0, 9.0, 9.0, 9.0, 9.0),
            ],
        )
        .await
        .unwrap();
        let read = read_candles(&root, "krx", "D", "005930");
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].ts, d1);
        assert_eq!(read[1].ts, d2);
        assert_eq!(read[1].close, 9.0); // last write wins on duplicate ts
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn venues_are_isolated_on_disk() {
        let fixture_dir = crate::test_temp::TestTempDir::new("candle-venue-test");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        merge_write(
            &root,
            "krx",
            "D",
            "005930",
            &[Candle::new(86_400, 1.0, 1.0, 1.0, 1.0, 10.0)],
        )
        .await
        .unwrap();
        merge_write(
            &root,
            "nxt",
            "D",
            "005930",
            &[Candle::new(86_400, 1.0, 1.0, 1.0, 1.0, 99.0)],
        )
        .await
        .unwrap();
        // Same ts, different venue → independent files/values.
        assert_eq!(read_candles(&root, "krx", "D", "005930")[0].volume, 10.0);
        assert_eq!(read_candles(&root, "nxt", "D", "005930")[0].volume, 99.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 일봉 ts 정규화: 규약값(UTC 자정)에는 항등, 과도기 KST-자정 epoch(전날
    /// 15:00 UTC)는 같은 KST 달력 날짜의 UTC 자정으로 복원된다.
    #[test]
    fn normalize_daily_ts_snaps_kst_midnight_to_utc_midnight() {
        // 2026-07-29 00:00 UTC (정상 규약) → 항등.
        let utc_midnight = 1_785_283_200;
        assert_eq!(normalize_daily_ts(utc_midnight), utc_midnight);
        // 2026-07-30 00:00 KST(= 07-29 15:00 UTC, 과도기 스탬프) → 07-30 UTC 자정.
        assert_eq!(normalize_daily_ts(1_785_337_200), 1_785_369_600);
        // KST 장중 시각(07-29 15:00 KST = 06:00 UTC)도 그 날짜 자정으로 접힌다.
        assert_eq!(normalize_daily_ts(utc_midnight + 6 * 3600), utc_midnight);
    }

    /// 과도기 오염 파일(같은 날짜가 UTC-자정·KST-자정 두 ts 로 공존)을 읽으면
    /// 일자당 1행으로 dedup 되고, 충돌 시 정상(UTC-자정) 행이 이기며, KST 행만
    /// 있는 날짜(실측: 07-30 NX 봉)는 제 날짜로 복원된다. 분봉은 건드리지 않는다.
    #[test]
    fn read_candles_collapses_transition_kst_stamped_daily_rows() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-heal-read");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let d29 = 1_785_283_200; // 2026-07-29 00:00 UTC
        let d30 = d29 + 86_400;
        let kst29 = d29 - 32_400; // 07-29 00:00 KST (과도기 스탬프)
        let kst30 = d30 - 32_400;
        write_candles(
            &root,
            "nxt",
            "D",
            "000660",
            &[
                Candle::new(kst29, 1.0, 1.0, 1.0, 1.0, 1.0), // 07-29 KST 스탬프(스테일)
                Candle::new(d29, 2.0, 2.0, 2.0, 2.0, 2.0),   // 07-29 정상
                Candle::new(kst30, 3.0, 3.0, 3.0, 3.0, 3.0), // 07-30 KST 스탬프만 존재
            ],
        )
        .unwrap();
        let read = read_candles(&root, "nxt", "D", "000660");
        assert_eq!(read.len(), 2);
        assert_eq!(
            (read[0].ts, read[0].close),
            (d29, 2.0),
            "정상 UTC-자정 행이 이긴다"
        );
        assert_eq!(
            (read[1].ts, read[1].close),
            (d30, 3.0),
            "KST 행만 있으면 제 날짜로 복원"
        );
        // 분봉(절대 시각 규약)은 정규화 대상이 아니다.
        let m = Candle::new(d29 + 3600, 1.0, 1.0, 1.0, 1.0, 1.0);
        write_candles(&root, "nxt", "1m", "000660", &[m]).unwrap();
        assert_eq!(read_candles(&root, "nxt", "1m", "000660")[0].ts, d29 + 3600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 병합 입력이 KST-자정 스탬프를 다시 흘려도 스토어에는 UTC-자정 1행만
    /// 남는다 — 재발 방지의 쓰기 계층.
    #[tokio::test]
    async fn merge_write_heals_kst_stamped_daily_input() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-heal-merge");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let d29 = 1_785_283_200;
        merge_write(
            &root,
            "nxt",
            "D",
            "000660",
            &[Candle::new(d29, 1.0, 1.0, 1.0, 1.0, 1.0)],
        )
        .await
        .unwrap();
        // 같은 날짜의 KST-자정 스탬프 봉(새 페치가 오염됐다 가정) → 덮어쓰기 1행.
        merge_write(
            &root,
            "nxt",
            "D",
            "000660",
            &[Candle::new(d29 - 32_400, 9.0, 9.0, 9.0, 9.0, 9.0)],
        )
        .await
        .unwrap();
        let raw = std::fs::read_to_string(csv_path(&root, "nxt", "D", "000660")).unwrap();
        assert_eq!(
            raw.lines().count(),
            1,
            "같은 날짜 두 ts 가 파일에 남으면 안 된다"
        );
        let read = read_candles(&root, "nxt", "D", "000660");
        assert_eq!((read[0].ts, read[0].close), (d29, 9.0), "새 페치가 이긴다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 시동 시 힐: 오염 파일(비-자정 ts 존재)만 정규화해 다시 쓰고, 정상 파일은
    /// 건드리지 않는다.
    #[test]
    fn heal_daily_ts_stamps_rewrites_only_contaminated_files() {
        fn write_legacy(
            root: &str,
            venue: &str,
            period: &str,
            code: &str,
            candles: &[Candle],
        ) -> Result<()> {
            let path = csv_path(root, venue, period, code);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(
                path,
                candles
                    .iter()
                    .map(|c| {
                        format!(
                            "{},{},{},{},{},{}\n",
                            c.ts, c.open, c.high, c.low, c.close, c.volume
                        )
                    })
                    .collect::<String>(),
            )?;
            Ok(())
        }

        let fixture_dir = crate::test_temp::TestTempDir::new("cs-heal-disk");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let d29 = 1_785_283_200;
        // 오염: 07-29 정상 + 07-29 KST 스탬프(중복) + 07-30 KST 스탬프(단독).
        write_legacy(
            &root,
            "nxt",
            "D",
            "000660",
            &[
                Candle::new(d29 - 32_400, 1.0, 1.0, 1.0, 1.0, 1.0),
                Candle::new(d29, 2.0, 2.0, 2.0, 2.0, 2.0),
                Candle::new(d29 + 54_000, 3.0, 3.0, 3.0, 3.0, 3.0),
            ],
        )
        .unwrap();
        // 정상 파일 + 분봉 파일(절대 시각 ts)은 그대로여야 한다.
        write_legacy(
            &root,
            "krx",
            "D",
            "005930",
            &[Candle::new(d29, 5.0, 5.0, 5.0, 5.0, 5.0)],
        )
        .unwrap();
        let minute_raw_before = {
            write_legacy(
                &root,
                "krx",
                "1m",
                "005930",
                &[Candle::new(d29 + 3_600, 1.0, 1.0, 1.0, 1.0, 1.0)],
            )
            .unwrap();
            std::fs::read_to_string(csv_path(&root, "krx", "1m", "005930")).unwrap()
        };
        heal_daily_ts_stamps(&root);
        let raw = std::fs::read_to_string(csv_path(&root, "nxt", "D", "000660")).unwrap();
        let rows: Vec<&str> = raw.lines().collect();
        assert_eq!(rows.len(), 2, "일자당 1행으로 접혀야 한다: {raw}");
        assert!(
            rows[0].starts_with(&format!("{d29},2")),
            "정상 행 우선: {raw}"
        );
        assert!(
            rows[1].starts_with(&format!("{},3", d29 + 86_400)),
            "단독 KST 행 복원: {raw}"
        );
        assert_eq!(
            std::fs::read_to_string(csv_path(&root, "krx", "D", "005930")).unwrap(),
            format!("{d29},5,5,5,5,5\n"),
            "정상 파일 불변"
        );
        assert_eq!(
            std::fs::read_to_string(csv_path(&root, "krx", "1m", "005930")).unwrap(),
            minute_raw_before,
            "분봉 파일 불변"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn venue_mapping() {
        assert_eq!(parse_venues("nxt, krx ,nxt"), vec!["nxt", "krx"]);
        assert_eq!(parse_venues(""), vec!["krx"]);
    }

    #[test]
    fn last_weekday_of_month_rolls_back_weekends() {
        for (y, m) in [(2026, 5), (2026, 2), (2026, 12), (2027, 1)] {
            let any = NaiveDate::from_ymd_opt(y, m, 15).unwrap();
            let lw = last_weekday_of_month(any);
            assert_eq!(lw.month(), m, "stays in month");
            assert!(
                !matches!(lw.weekday(), Weekday::Sat | Weekday::Sun),
                "is a weekday: {lw}"
            );
            // No weekday exists after lw within the same month.
            let mut probe = lw + Duration::days(1);
            while probe.month() == m {
                assert!(matches!(probe.weekday(), Weekday::Sat | Weekday::Sun));
                probe += Duration::days(1);
            }
        }
    }

    #[test]
    fn scheduled_candidates_do_not_hide_holiday_boundaries() {
        let periods = scheduled_periods();
        for period in ["D", "W", "M", "Y"] {
            assert!(periods.contains(&period.into()));
        }
    }

    #[test]
    fn parse_hhmm_defaults_on_garbage() {
        assert_eq!(parse_hhmm("20:30"), (20, 30));
        assert_eq!(parse_hhmm("09:05"), (9, 5));
        assert_eq!(parse_hhmm("bad"), (20, 10));
        assert_eq!(parse_hhmm("99:99"), (20, 10));
    }

    /// 반례: `.env.example` 에 있던 옛 `CANDLE_UPDATE_AT(_KRX)=16:10` 이 남은 설치.
    /// KRX 일봉 거래량은 하루 전체라 16:10 갱신·확정은 결함 — 코어가 20:10 으로 올린다.
    /// 환경변수는 자식 프로세스에서만 바꾼다(병렬 시험과 격리).
    #[test]
    fn stale_early_kr_update_time_is_raised_to_after_market_settlement() {
        if std::env::var("KR_SETTLE_FLOOR_FIXTURE").is_err() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "candle_store::tests::stale_early_kr_update_time_is_raised_to_after_market_settlement",
                    "--nocapture",
                ])
                .env("KR_SETTLE_FLOOR_FIXTURE", "1")
                .env("CANDLE_UPDATE_AT", "16:10")
                .env("CANDLE_UPDATE_AT_KRX", "16:10")
                .env("CANDLE_UPDATE_AT_NXT", "20:30")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed"),
                "{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        assert_eq!(configured_venue_update_time("krx"), "16:10");
        assert_eq!(venue_update_time("krx"), "20:10");
        assert_eq!(venue_settle_hhmm("krx"), (20, 10));
        assert_eq!(venue_settle_hhmm("nxt"), (20, 30));
        assert_eq!(venue_settle_hhmm("unified"), (20, 30));
        let day = NaiveDate::from_ymd_opt(2026, 9, 14).unwrap();
        let ts = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for (h, m, unsettled) in [(16, 9, true), (16, 11, true), (20, 9, true), (20, 11, false)] {
            assert_eq!(
                is_unsettled_daily_bar(ts, "D", "krx", day.and_hms_opt(h, m, 0).unwrap()),
                unsettled,
                "{h:02}:{m:02}"
            );
        }
    }

    #[test]
    fn b26_domestic_minutes_use_venue_policy_and_read_unified_store() {
        let dir = crate::test_temp::TestTempDir::new("b26-kr-minute");
        let root = dir.as_str();
        use crate::collection_targets::{self as targets, Market};
        targets::test_admit(root, &["005930"], &[]);
        assert_eq!(minute_periods(), ["1m"]);
        assert!(kr_minute_leg_admitted(root, "krx", "005930", "1m"));
        assert!(kr_minute_leg_admitted(root, "nxt", "005930", "1m"));
        assert!(!kr_minute_leg_admitted(root, "unified", "005930", "1m"));
        assert!(!kr_minute_leg_admitted(root, "krx", "005930", "15m"));
        let bar = Candle::new(1_788_747_660, 1., 2., 1., 2., 3.);
        assert!(read_for_timeframe(root, "unified", "005930", "1m").is_empty());
        // The unified read path can see an existing legacy file, even though
        // the direct KIS writer has no unified minute coordinate.
        let csv = csv_path(root, "unified", "1m", "005930");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(csv, crate::candle_csv::Row::legacy(bar).encode()).unwrap();
        assert_eq!(read_for_timeframe(root, "unified", "005930", "1m")[0].close, 2.);
        let path = targets::path(root, Market::Kr);
        let mut policy: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        policy["minute_collection_default"] = serde_json::json!(false);
        std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
        assert!(!kr_minute_leg_admitted(root, "krx", "005930", "1m"));
        assert!(kr_minute_leg_admitted(root, "krx", "005930", "D"));
    }

    #[test]
    fn minute_ncnt_distinguishes_minutes_from_daily() {
        assert_eq!(minute_ncnt("15m"), Some(15));
        assert_eq!(minute_ncnt("1m"), Some(1));
        assert_eq!(minute_ncnt("120m"), Some(120));
        // Daily / month tokens must NOT be treated as minute.
        assert_eq!(minute_ncnt("D"), None);
        assert_eq!(minute_ncnt("M"), None);
        assert_eq!(minute_ncnt("1mo"), None);
        assert_eq!(minute_ncnt("m"), None);
    }

    #[tokio::test]
    async fn b26_kr_off_stops_page_reservations_and_resumes_old_venue_date_after_replacement() {
        use crate::collection_targets::{self as targets, Market};
        use serde_json::{json, Value};

        let root_dir = crate::test_temp::TestTempDir::new("b26-kr-minute-carry");
        let root = root_dir.to_path_buf();
        let data_root = root_dir.as_str();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(data_root);
        targets::test_admit(&root, &["005930"], &[]);
        let policy = targets::path(data_root, Market::Kr);
        let on: Value = serde_json::from_slice(&std::fs::read(&policy).unwrap()).unwrap();
        let mut off = on.clone();
        off["minute_collection_default"] = json!(false);
        let calls = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen = calls.clone();
        let mock_policy = policy.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/005930",
            axum::routing::get(move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let mut sent = seen.lock().unwrap();
                sent.push((query["to"].clone(), query["time"].clone()));
                let rows: Vec<_> = if sent.len() == 1 {
                    crate::backfill_util::write_atomic(&mock_policy, &off.to_string()).unwrap();
                    (601..=720).collect()
                } else {
                    (540..=600).collect()
                };
                let rows: Vec<_> = rows.into_iter().rev().map(|minute| json!({
                    "stck_bsop_date":"20260930","stck_cntg_hour":format!("{:02}{:02}00", minute / 60, minute % 60),
                    "stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_prpr":"105","cntg_vol":"10"
                })).collect();
                let raw = json!({"rt_cd":"0","output2":rows}).to_string();
                async move { axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes())})) }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(), ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(data_root).unwrap()),
            data_root: data_root.into(), gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        };
        let task = UpdateTask { venue: "krx".into(), code: "005930".into(), period: "1m".into(),
            key: "krx:005930:1m".into(), catch_up: None };
        let mut d1 = UpdateProgress { campaign_id: "fixture-D1".into(), target_date: "2026-09-30".into(),
            ..Default::default() };
        let id = coordinate_id(&d1, &task);
        d1.coordinates.insert(id.clone(), UpdateCoordinateState {
            campaign_id: d1.campaign_id.clone(), asset: "equity".into(), market: "kr".into(),
            venue: task.venue.clone(), symbol: task.code.clone(), timeframe: task.period.clone(),
            bucket_id: d1.target_date.clone(),
            kis_pages: Some(kis_pages::Journal::new("1m", "20260930", "20260930").unwrap()),
            ..Default::default()
        });
        let mut executor = ProductionUpdateExecutor { state: &state, allow_rebase: true, max_physical_attempts: None };
        let timing = UpdateTiming::production(&["krx".into()], 0);
        assert!(matches!(run_one_update_task(data_root, &mut d1, &task, &mut executor,
            &timing, std::time::Instant::now()).await.unwrap(), TaskDisposition::Settled));
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert!(d1.coordinates[&id].minute_policy_execution.is_some());
        assert_eq!(d1.coordinates[&id].kis_physical_calls, 1);
        let path = csv_path(data_root, "krx", "1m", "005930");
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 120);

        preserve_retired_kr_minutes(data_root, &parallel_update::load(data_root).unwrap()).unwrap();
        let d2 = UpdateProgress {
            campaign_id: "fixture-D2".into(), target_date: "2026-10-01".into(), venues: vec!["nxt".into()],
            ..Default::default()
        };
        save_update_progress(data_root, &d2).unwrap();
        let active_before = std::fs::read(update_progress_path(data_root)).unwrap();
        crate::backfill_util::write_atomic(&policy, &on.to_string()).unwrap();
        let mut active = UpdateProgress::default();
        resume_retired_kr_minutes(data_root, &mut executor, &timing, std::time::Instant::now(), &mut active).await.unwrap();
        assert_eq!(*calls.lock().unwrap(), [("20260930".into(), "235900".into()),
            ("20260930".into(), "100000".into())]);
        assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 181);
        assert_eq!(std::fs::read(update_progress_path(data_root)).unwrap(), active_before);
        assert_eq!(std::fs::read_dir(store_dir(data_root).join("minute-carry")).unwrap().count(), 0);
        server.abort();
        let _ = server.await;
    }

    #[test]
    fn parse_periods_arg_handles_daily_and_minute() {
        assert_eq!(parse_periods_arg(Some("D,15m")), vec!["D", "15m"]);
        assert_eq!(parse_periods_arg(Some("15m,5m")), vec!["15m", "5m"]);
        // Unknown tokens dropped; daily uppercased.
        assert_eq!(parse_periods_arg(Some("d,foo,w")), vec!["D", "W"]);
        // Default includes daily D/W/M/Y + configured minute (default 1m).
        let def = parse_periods_arg(None);
        assert!(def.contains(&"D".to_string()) && def.contains(&"1m".to_string()));
    }

    /// KST calendar date of a bar ts, mirroring newest_stored_bar_date's decode.
    fn ts_date(ts: i64) -> NaiveDate {
        chrono::DateTime::from_timestamp(ts, 0)
            .unwrap()
            .date_naive()
    }

    #[test]
    fn minute_store_plausibility_flags_empty_and_shallow() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-plaus");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        // "today" aligned to the fixture bars so only DEPTH decides in this test
        // (recency has its own test below).
        let today = ts_date(1_780_000_000 + 30_000 * 60);
        // Missing file → implausible.
        assert!(!minute_store_plausibly_complete(
            &root, "krx", "1m", "000001", 1, today
        ));
        // Empty file → implausible.
        write_candles(&root, "krx", "1m", "000002", &[]).unwrap();
        assert!(!minute_store_plausibly_complete(
            &root, "krx", "1m", "000002", 1, today
        ));
        // Shallow (~2k bars, the observed truncation shape) → implausible for 1m.
        let shallow: Vec<Candle> = (0..2000)
            .map(|i| Candle::new(1_780_000_000 + i * 60, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect();
        write_candles(&root, "krx", "1m", "000003", &shallow).unwrap();
        assert!(!minute_store_plausibly_complete(
            &root,
            "krx",
            "1m",
            "000003",
            1,
            ts_date(shallow.last().unwrap().ts)
        ));
        // Deep (≥ quarter of a full year ≈ 24k bars for 1m) + fresh → plausible.
        let deep: Vec<Candle> = (0..30_000)
            .map(|i| Candle::new(1_780_000_000 + i * 60, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect();
        write_candles(&root, "krx", "1m", "000004", &deep).unwrap();
        assert!(minute_store_plausibly_complete(
            &root, "krx", "1m", "000004", 1, today
        ));
        // The same 2k bars ARE plausible for 15m (full year ≈ 6.4k, quarter ≈ 1.6k).
        write_candles(&root, "krx", "15m", "000003", &shallow).unwrap();
        assert!(minute_store_plausibly_complete(
            &root,
            "krx",
            "15m",
            "000003",
            15,
            ts_date(shallow.last().unwrap().ts)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn minute_store_recency_flags_stale_but_deep_store() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-stale");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let deep: Vec<Candle> = (0..30_000)
            .map(|i| Candle::new(1_780_000_000 + i * 60, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect();
        write_candles(&root, "krx", "1m", "000010", &deep).unwrap();
        let newest = ts_date(deep.last().unwrap().ts);
        // Fresh deep store (newest bar within the weekend/holiday tolerance) → complete.
        let fresh_today = newest + Duration::days(MINUTE_STORE_MAX_STALE_DAYS);
        assert!(minute_store_plausibly_complete(
            &root,
            "krx",
            "1m",
            "000010",
            1,
            fresh_today
        ));
        assert!(!minute_store_stale(
            &root,
            "krx",
            "1m",
            "000010",
            fresh_today
        ));
        // Stale-but-deep (updater frozen for two weeks — the 2026-07-10 incident
        // shape) → NOT complete, so the next backfill re-queues and re-fetches it.
        let stale_today = newest + Duration::days(14);
        assert!(!minute_store_plausibly_complete(
            &root,
            "krx",
            "1m",
            "000010",
            1,
            stale_today
        ));
        assert!(minute_store_stale(
            &root,
            "krx",
            "1m",
            "000010",
            stale_today
        ));
        // Empty stores are never STALE (the settled genuine-empty probe for an
        // NXT-unlisted symbol must not be re-fetched every run).
        write_candles(&root, "krx", "1m", "000011", &[]).unwrap();
        assert!(!minute_store_stale(
            &root,
            "krx",
            "1m",
            "000011",
            stale_today
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn progress_deserializes_checkpoints_without_minute_settled() {
        // An on-disk _progress.json written by an older binary has no
        // `minute_settled`; it must still parse (a parse failure would make
        // load_progress fall back to Default and wipe `completed` entirely).
        let old = r#"{
            "running": true, "total": 10, "done": 3, "errors": 0, "current": "",
            "periods": ["1m"], "venues": ["krx"], "throttle_ms": 400,
            "started_at": "", "updated_at": "", "finished_at": null,
            "completed": ["krx:005930:1m"]
        }"#;
        let p: BackfillProgress = serde_json::from_str(old).unwrap();
        assert!(p.running);
        assert!(p.completed.contains("krx:005930:1m"));
        assert!(p.minute_settled.is_empty());
    }

    #[test]
    fn read_for_timeframe_routes_minute_to_its_store() {
        let fixture_dir = crate::test_temp::TestTempDir::new("cs-min");
        let dir = fixture_dir.to_path_buf();
        let root = dir.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let bars = vec![Candle::new(1_782_000_000, 1.0, 2.0, 0.5, 1.5, 10.0)];
        write_candles(&root, "nxt", "15m", "005930", &bars).unwrap();
        let got = read_for_timeframe(&root, "nxt", "005930", "15m");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].close, 1.5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod c3_f2_tests {
    use super::*;
    #[test]
    fn partial_backfill_keeps_other_keys_and_reload_pending() {
        let reseed=BTreeSet::from(["005930".into()]);
        let venues=vec!["krx".into()]; let periods=vec!["D".into()];
        let mut progress=BackfillProgress { completed:HashSet::<String>::from(["krx:005930:D".into(),"krx:005930:1m".into(),"nxt:005930:W".into()]), ..Default::default() };
        let applied = apply_reseed_scope(&mut progress,&reseed,&venues,&periods,&BTreeSet::new());
        let completed=&progress.completed;
        assert_eq!(completed.len(),2); assert!(completed.contains("krx:005930:1m")); assert!(completed.contains("nxt:005930:W"));
        assert!(reseed_finished_for_scope(&reseed,&venues,&periods).is_empty());
        assert_eq!(reseed_finished_for_scope(&reseed,&parse_venues("krx,nxt"),&parse_periods_arg(None)),reseed);
        progress.completed.insert("krx:005930:D".into()); // The partial run finished D.
        apply_reseed_scope(&mut progress,&reseed,&parse_venues("krx,nxt"),&parse_periods_arg(Some("D,W,M,Y,1m,15m")),&applied);
        assert_eq!(progress.completed, HashSet::from(["krx:005930:D".into()]));
    }
}

#[cfg(test)]
mod l9_manifest_hash_tests {
    use super::*;

    fn task(period: &str, code: &str) -> UpdateTask {
        UpdateTask {
            venue: "krx".into(),
            code: code.into(),
            period: period.into(),
            key: format!("krx:{code}:{period}"),
            catch_up: None,
        }
    }

    #[test]
    fn denominator_hash_matches_frozen_manifest_after_daily_first_ordering() {
        let root = crate::test_temp::TestTempDir::new("l9-manifest-hash");
        let root = root.to_string_lossy().into_owned();
        // Key order puts 1m before D for 005930, so prioritising really reorders.
        let mut tasks = vec![task("1m", "005930"), task("D", "005930"), task("D", "000660")];
        let before: Vec<String> = tasks.iter().map(|t| t.key.clone()).collect();
        let denominator_hash = ordered_coordinates_hash(&mut tasks).unwrap();
        assert_ne!(before, tasks.iter().map(|t| t.key.clone()).collect::<Vec<_>>());
        let frozen_work_ref = crate::candle_due::freeze_work(&root, &tasks).unwrap();
        assert_eq!(denominator_hash, frozen_work_ref);
    }
}
