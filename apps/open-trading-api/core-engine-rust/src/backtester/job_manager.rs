use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{BacktestResult, RunRequest};

/// 완료·실패 작업을 메모리에 붙잡아 두는 기본 상한과 보존 기간.
const DEFAULT_MAX_JOBS: usize = 256;
const DEFAULT_TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Serialize)]
pub struct JobStatus {
    pub job_id: String,
    pub state: String,
    pub progress: u8,
    pub strategy_name: String,
    pub symbols: Vec<String>,
    pub start_date: String,
    pub end_date: String,
    pub created_at: String,
    pub updated_at: String,
    pub result_available: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub data_warnings_count: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub membership_ledger_unavailable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub logs: Vec<String>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[derive(Debug, Clone)]
struct StoredJob {
    status: JobStatus,
    result: Option<BacktestResult>,
    /// 완료·실패 시각. TTL 자동 회수와 상한 회수의 순서 기준이다.
    finished_at: Option<Instant>,
    /// 실행 취소 요청 플래그. 봉 루프가 매 봉마다 읽는다.
    cancel_token: Arc<AtomicBool>,
}

/// `JobStore::cancel` 결과. 완료·실패·기취소 작업은 상태를 바꾸지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelOutcome {
    Cancelled,
    NotCancellable(String),
    NotFound,
}

struct JobStoreInner {
    jobs: HashMap<String, StoredJob>,
    cancels: HashMap<String, tokio::task::AbortHandle>,
    max_jobs: usize,
    ttl: Duration,
}

pub struct JobStore {
    inner: RwLock<JobStoreInner>,
}

impl Default for JobStore {
    fn default() -> Self {
        Self::with_limits(DEFAULT_MAX_JOBS, DEFAULT_TTL)
    }
}

impl JobStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 결정론적 단위 시험용 상한·TTL 생성자.
    pub fn with_limits(max_jobs: usize, ttl: Duration) -> Self {
        Self {
            inner: RwLock::new(JobStoreInner {
                jobs: HashMap::new(),
                cancels: HashMap::new(),
                max_jobs,
                ttl,
            }),
        }
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, JobStoreInner> {
        self.inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, JobStoreInner> {
        self.inner
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// TTL 을 지난 완료·실패 작업과 상한 초과분(가장 오래된 완료 작업부터)을 회수한다.
    /// 진행 중(`pending`/`running`) 작업은 회수하지 않는다.
    fn evict(inner: &mut JobStoreInner) {
        inner
            .jobs
            .retain(|_, job| job.finished_at.is_none_or(|at| at.elapsed() <= inner.ttl));
        inner.cancels.retain(|id, _| inner.jobs.contains_key(id));
        while inner.jobs.len() > inner.max_jobs {
            let oldest = inner
                .jobs
                .iter()
                .filter_map(|(id, job)| job.finished_at.map(|at| (id.clone(), at)))
                .min_by_key(|(_, at)| *at)
                .map(|(id, _)| id);
            match oldest {
                Some(id) => {
                    inner.jobs.remove(&id);
                    inner.cancels.remove(&id);
                }
                None => break,
            }
        }
    }

    pub fn submit(&self, req: &RunRequest, job_id: &str) -> JobStatus {
        let now = chrono::Utc::now().to_rfc3339();
        let status = JobStatus {
            job_id: job_id.to_string(),
            state: "pending".to_string(),
            progress: 0,
            strategy_name: req.strategy_name.clone(),
            symbols: req.symbols.clone(),
            start_date: req.start_date.clone(),
            end_date: req.end_date.clone(),
            created_at: now.clone(),
            updated_at: now,
            result_available: false,
            data_warnings_count: 0,
            membership_ledger_unavailable: false,
            error: None,
            error_code: None,
            logs: vec!["백테스트 실행을 기다리고 있습니다.".to_string()],
        };

        let mut guard = self.write();
        guard.jobs.insert(
            job_id.to_string(),
            StoredJob {
                status: status.clone(),
                result: None,
                finished_at: None,
                cancel_token: Arc::new(AtomicBool::new(false)),
            },
        );
        Self::evict(&mut guard);
        status
    }

    /// 작업의 취소 플래그. 작업이 없으면 `None`.
    pub fn cancel_token(&self, job_id: &str) -> Option<Arc<AtomicBool>> {
        self.read().jobs.get(job_id).map(|job| Arc::clone(&job.cancel_token))
    }

    /// `pending`/`running` 작업만 `cancelled` 로 전이하고 실행 태스크를 중단한다.
    /// 이미 끝난 작업은 삭제·덮어쓰기 없이 `NotCancellable` 을 돌려준다.
    pub fn cancel(&self, job_id: &str) -> CancelOutcome {
        let mut guard = self.write();
        let Some(job) = guard.jobs.get_mut(job_id) else {
            return CancelOutcome::NotFound;
        };
        if !matches!(job.status.state.as_str(), "pending" | "running") {
            return CancelOutcome::NotCancellable(job.status.state.clone());
        }
        job.status.state = "cancelled".to_string();
        job.status.progress = 100;
        job.status.updated_at = chrono::Utc::now().to_rfc3339();
        job.status.result_available = false;
        job.status.logs.push("사용자가 백테스트를 취소했습니다.".to_string());
        job.finished_at = Some(Instant::now());
        job.cancel_token.store(true, Ordering::Relaxed);
        let handle = guard.cancels.remove(job_id);
        Self::evict(&mut guard);
        drop(guard);
        if let Some(handle) = handle {
            handle.abort();
        }
        CancelOutcome::Cancelled
    }

    /// DELETE·취소된 작업의 실행 태스크를 중단할 핸들을 등록한다. 이미 없거나 취소됐으면 즉시 중단.
    pub fn register_cancel(&self, job_id: &str, handle: tokio::task::AbortHandle) {
        let mut guard = self.write();
        if guard
            .jobs
            .get(job_id)
            .is_some_and(|job| job.status.state != "cancelled")
        {
            guard.cancels.insert(job_id.to_string(), handle);
        } else {
            drop(guard);
            handle.abort();
        }
    }

    pub fn mark_running(&self, job_id: &str, log: impl Into<String>) {
        if let Some(job) = self.write().jobs.get_mut(job_id) {
            if job.status.state == "cancelled" {
                return;
            }
            job.status.state = "running".to_string();
            job.status.progress = 40;
            job.status.updated_at = chrono::Utc::now().to_rfc3339();
            job.status.logs.push(log.into());
        }
    }

    fn completed_status(result: &BacktestResult) -> (usize, bool) {
        (
            result.data_warnings.len(),
            result
                .membership_evidence
                .iter()
                .any(|evidence| evidence.status == "ledger_unavailable"),
        )
    }

    fn apply_result(job: &mut StoredJob, result: &BacktestResult) {
        let now = chrono::Utc::now().to_rfc3339();
        let (data_warnings_count, membership_ledger_unavailable) = Self::completed_status(result);
        job.status.state = "completed".to_string();
        job.status.progress = 100;
        job.status.updated_at = now;
        job.status.result_available = true;
        job.status.data_warnings_count = data_warnings_count;
        job.status.membership_ledger_unavailable = membership_ledger_unavailable;
        job.status.error = None;
        job.status.error_code = None;
        job.status.logs.push("백테스트가 완료되었습니다.".to_string());
        job.result = Some(result.clone());
        job.finished_at = Some(Instant::now());
    }

    /// 기존 계약 유지: 작업이 없으면(단위 시험의 직접 호출) 새로 만든다.
    #[allow(dead_code)] // Direct unit-test compatibility path; runtime uses save_result_if_present.
    pub fn save_result(&self, job_id: &str, result: &BacktestResult) {
        let now = chrono::Utc::now().to_rfc3339();
        let (data_warnings_count, membership_ledger_unavailable) = Self::completed_status(result);
        let mut guard = self.write();
        if let Some(job) = guard.jobs.get_mut(job_id) {
            Self::apply_result(job, result);
            guard.cancels.remove(job_id);
            Self::evict(&mut guard);
            return;
        }
        guard.jobs.insert(
            job_id.to_string(),
            StoredJob {
                status: JobStatus {
                    job_id: job_id.to_string(),
                    state: "completed".to_string(),
                    progress: 100,
                    strategy_name: result.strategy_name.clone(),
                    symbols: Vec::new(),
                    start_date: result.start_date.clone(),
                    end_date: result.end_date.clone(),
                    created_at: now.clone(),
                    updated_at: now,
                    result_available: true,
                    data_warnings_count,
                    membership_ledger_unavailable,
                    error: None,
                    error_code: None,
                    logs: vec!["백테스트가 완료되었습니다.".to_string()],
                },
                result: Some(result.clone()),
                finished_at: Some(Instant::now()),
                cancel_token: Arc::new(AtomicBool::new(false)),
            },
        );
        Self::evict(&mut guard);
    }

    /// 실행 중 `DELETE` 된 작업은 완료 시 되살리지 않는다. 존재할 때만 갱신한다.
    pub fn save_result_if_present(&self, job_id: &str, result: &BacktestResult) -> bool {
        let mut guard = self.write();
        let Some(job) = guard.jobs.get_mut(job_id) else {
            return false;
        };
        if job.status.state == "cancelled" {
            return false;
        }
        Self::apply_result(job, result);
        guard.cancels.remove(job_id);
        Self::evict(&mut guard);
        true
    }

    pub fn fail(&self, job_id: &str, error_code: Option<&str>, message: &str) {
        let mut guard = self.write();
        if let Some(job) = guard.jobs.get_mut(job_id) {
            // 취소된 작업을 취소 중단 오류로 덮어쓰지 않는다.
            if job.status.state == "cancelled" {
                return;
            }
            job.status.state = "failed".to_string();
            job.status.progress = 100;
            job.status.updated_at = chrono::Utc::now().to_rfc3339();
            job.status.result_available = false;
            job.status.error = Some(message.to_string());
            job.status.error_code = error_code.map(str::to_string);
            job.status.logs.push(message.to_string());
            job.finished_at = Some(Instant::now());
            guard.cancels.remove(job_id);
            Self::evict(&mut guard);
        }
    }

    pub fn status(&self, job_id: &str) -> Option<JobStatus> {
        self.read().jobs.get(job_id).map(|job| job.status.clone())
    }

    pub fn result(&self, job_id: &str) -> Option<BacktestResult> {
        self.read()
            .jobs
            .get(job_id)
            .and_then(|job| job.result.clone())
    }

    pub fn list(&self) -> Vec<JobStatus> {
        let mut guard = self.write();
        Self::evict(&mut guard);
        let mut jobs = guard
            .jobs
            .values()
            .map(|job| job.status.clone())
            .collect::<Vec<_>>();
        jobs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        jobs
    }

    /// 작업을 삭제하고, 실행 중이면 그 태스크를 중단한다.
    pub fn remove(&self, job_id: &str) -> bool {
        let mut guard = self.write();
        let removed = guard.jobs.remove(job_id).is_some();
        if let Some(handle) = guard.cancels.remove(job_id) {
            drop(guard);
            handle.abort();
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> RunRequest {
        RunRequest {
            symbols: vec!["005930".into()],
            start_date: "2026-01-02".into(),
            end_date: "2026-03-31".into(),
            ..Default::default()
        }
    }

    #[test]
    fn bt92_capacity_reclaims_oldest_finished_before_inserting() {
        let store = JobStore::with_limits(2, Duration::from_secs(3_600));
        let req = request();
        store.submit(&req, "a");
        store.fail("a", None, "a failed");
        store.submit(&req, "b");
        store.fail("b", None, "b failed");
        store.submit(&req, "c");
        let ids = store.list().into_iter().map(|status| status.job_id).collect::<Vec<_>>();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(!ids.contains(&"a".to_string()), "{ids:?}");
        assert!(ids.contains(&"b".to_string()) && ids.contains(&"c".to_string()), "{ids:?}");
    }

    #[test]
    fn bt92_capacity_never_evicts_active_jobs() {
        let store = JobStore::with_limits(1, Duration::from_secs(3_600));
        let req = request();
        store.submit(&req, "pending");
        store.submit(&req, "running");
        store.mark_running("running", "started");
        let mut ids = store.list().into_iter().map(|status| status.job_id).collect::<Vec<_>>();
        ids.sort();
        assert_eq!(ids, vec!["pending".to_string(), "running".to_string()]);
    }

    #[test]
    fn bt92_ttl_reclaims_finished_jobs_only() {
        let store = JobStore::with_limits(16, Duration::from_millis(1));
        let req = request();
        store.submit(&req, "done");
        store.fail("done", None, "finished");
        store.submit(&req, "active");
        std::thread::sleep(Duration::from_millis(5));
        let ids = store.list().into_iter().map(|status| status.job_id).collect::<Vec<_>>();
        assert_eq!(ids, vec!["active".to_string()]);
    }

    #[test]
    fn bt92_deleted_job_is_not_resurrected_by_late_result() {
        let store = JobStore::with_limits(16, Duration::from_secs(3_600));
        let req = RunRequest {
            symbols: vec!["AAPL".into()],
            start_date: "2026-01-02".into(),
            end_date: "2026-01-02".into(),
            interval: "1d".into(),
            market: "us".into(),
            initial_capital: 1_000.0,
            ..Default::default()
        };
        let ts = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap()
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let candles = std::collections::HashMap::from([(
            "AAPL".to_string(),
            vec![crate::candle::Candle::new(ts, 100., 100., 100., 100., 1_000.)],
        )]);
        let result = crate::backtester::run(&req, &candles, None, None, None, None).unwrap();

        store.submit(&req, "deleted");
        assert!(store.remove("deleted"));
        assert!(!store.save_result_if_present("deleted", &result));
        assert!(store.status("deleted").is_none());
        // Direct save_result remains the documented unit-test-compatible insert.
        store.save_result("direct", &result);
        assert_eq!(store.status("direct").unwrap().state, "completed");
    }

    #[test]
    fn s2c_cancel_only_active_jobs_and_keeps_finished_ones() {
        let store = JobStore::with_limits(16, Duration::from_secs(3_600));
        let req = request();
        assert_eq!(store.cancel("missing"), CancelOutcome::NotFound);
        store.submit(&req, "run");
        store.mark_running("run", "started");
        let token = store.cancel_token("run").unwrap();
        assert_eq!(store.cancel("run"), CancelOutcome::Cancelled);
        assert!(token.load(Ordering::Relaxed));
        let status = store.status("run").unwrap();
        assert_eq!(status.state, "cancelled");
        assert!(!status.result_available);
        assert!(status.logs.last().unwrap().contains("취소"));
        // 취소 후의 늦은 진행/실패·결과는 상태를 덮지 않는다.
        store.mark_running("run", "late progress");
        store.fail("run", None, "BACKTEST_CANCELLED");
        assert_eq!(store.status("run").unwrap().state, "cancelled");
        assert_eq!(store.cancel("run"), CancelOutcome::NotCancellable("cancelled".into()));
        store.submit(&req, "bad");
        store.fail("bad", None, "boom");
        assert_eq!(store.cancel("bad"), CancelOutcome::NotCancellable("failed".into()));
        assert_eq!(store.status("bad").unwrap().state, "failed");
    }

    #[test]
    fn bt92_poisoned_lock_is_recovered() {
        let store = JobStore::with_limits(16, Duration::from_secs(3_600));
        let req = request();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = store.inner.write().unwrap();
            panic!("poison the job store");
        }));
        let status = store.submit(&req, "after-poison");
        assert_eq!(status.state, "pending");
        assert_eq!(store.status("after-poison").unwrap().state, "pending");
    }
}
