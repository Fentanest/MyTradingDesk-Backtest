use std::collections::HashMap;

use serde::Serialize;

use super::{BacktestResult, RunRequest};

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
}

#[derive(Default)]
pub struct JobStore {
    inner: std::sync::RwLock<HashMap<String, StoredJob>>,
}

impl JobStore {
    pub fn new() -> Self {
        Self::default()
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

        let mut guard = self.inner.write().unwrap();
        guard.insert(
            job_id.to_string(),
            StoredJob {
                status: status.clone(),
                result: None,
            },
        );
        status
    }

    pub fn mark_running(&self, job_id: &str, log: impl Into<String>) {
        if let Some(job) = self.inner.write().unwrap().get_mut(job_id) {
            job.status.state = "running".to_string();
            job.status.progress = 40;
            job.status.updated_at = chrono::Utc::now().to_rfc3339();
            job.status.logs.push(log.into());
        }
    }

    pub fn save_result(&self, job_id: &str, result: &BacktestResult) {
        let now = chrono::Utc::now().to_rfc3339();
        let data_warnings_count = result.data_warnings.len();
        let membership_ledger_unavailable = result
            .membership_evidence
            .iter()
            .any(|evidence| evidence.status == "ledger_unavailable");
        let mut guard = self.inner.write().unwrap();
        if let Some(job) = guard.get_mut(job_id) {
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
            return;
        }

        guard.insert(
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
            },
        );
    }

    pub fn fail(&self, job_id: &str, error_code: Option<&str>, message: &str) {
        if let Some(job) = self.inner.write().unwrap().get_mut(job_id) {
            job.status.state = "failed".to_string();
            job.status.progress = 100;
            job.status.updated_at = chrono::Utc::now().to_rfc3339();
            job.status.result_available = false;
            job.status.error = Some(message.to_string());
            job.status.error_code = error_code.map(str::to_string);
            job.status.logs.push(message.to_string());
        }
    }

    pub fn status(&self, job_id: &str) -> Option<JobStatus> {
        self.inner
            .read()
            .unwrap()
            .get(job_id)
            .map(|job| job.status.clone())
    }

    pub fn result(&self, job_id: &str) -> Option<BacktestResult> {
        self.inner
            .read()
            .unwrap()
            .get(job_id)
            .and_then(|job| job.result.clone())
    }

    pub fn list(&self) -> Vec<JobStatus> {
        let mut jobs = self
            .inner
            .read()
            .unwrap()
            .values()
            .map(|job| job.status.clone())
            .collect::<Vec<_>>();
        jobs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        jobs
    }

    pub fn remove(&self, job_id: &str) -> bool {
        self.inner.write().unwrap().remove(job_id).is_some()
    }
}
