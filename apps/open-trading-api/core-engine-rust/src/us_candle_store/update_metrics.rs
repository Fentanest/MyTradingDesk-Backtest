//! CAL-0d: run-local, diagnostic-only timing. Never a campaign authority.
//! Coordinator v2 exposes only the LAST physical attempt's queue/broker time.
//! Keep those lower bounds separate from whole RPC time; missing responses do
//! not prove zero sends. No request, response, URL, credential or error text is
//! retained here. Nested durations must not be added as disjoint wall time.
use serde::Serialize;
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Metrics {
    pub walk_throttle_sleep_ms: u64,
    pub walk_throttle_retries: u64,
    pub coordinator_result_success: u64,
    pub coordinator_result_throttle: u64,
    pub coordinator_result_http_5xx: u64,
    pub coordinator_result_transport_error: u64,
    pub coordinator_result_queued_outside_window: u64,
    pub coordinator_result_other: u64,
    pub coordinator_http_5xx: u64,
    pub updater_error_storage_pending: u64,
    pub updater_error_generation_busy: u64,
    pub updater_error_recovery_conflict: u64,
    pub updater_error_basis_mismatch: u64,
    pub updater_error_provider_global: u64,
    pub updater_error_provider_response_invalid: u64,
    pub updater_error_provider_transient: u64,
    pub updater_error_credential_unavailable: u64,
    pub updater_error_nonpositive_price: u64,
    pub updater_error_provider_empty: u64,
    pub updater_error_integrity_rejected: u64,
    pub updater_error_other: u64,
    pub retry_after_absent: u64,
    pub retry_after_zero: u64,
    pub retry_after_1_60s: u64,
    pub retry_after_61_300s: u64,
    pub retry_after_over_300s: u64,
    pub max_retry_after_s: u64,
    pub ls_pages: u64,
    pub peak_inflight: u64,
    pub checkpoint_bytes: u64,
    pub checkpoint_writes: u64,
    pub wal_csv_ms: u64,
    pub calendar_projection_ms: u64,
    pub elapsed_ms: u64,
    pub executor_ms: u64,
    pub backoff_ms: u64,
    pub retry_wait_requested_ms: u64,
    pub window_rejected_wait_ms: u64,
    pub checkpoint_ms: u64,
    pub merge_ms: u64,
    pub storage_lock_ms: u64,
    pub coordinator_rpc_ms: u64,
    pub coordinator_rpc_attempts: u64,
    pub coordinator_responses: u64,
    pub coordinator_unobserved: u64,
    pub last_attempt_permit_ms: u64,
    pub last_attempt_broker_ms: u64,
    pub coordinator_timing_missing: u64,
    pub g3203_sends_reported: u64,
    pub g3204_sends_reported: u64,
    pub kis_gateway_ms: u64,
    pub kis_gateway_requests: u64,
    pub ls_executions: u64,
    pub kis_executions: u64,
}

tokio::task_local! {
    static ACTIVE: Arc<Mutex<Metrics>>;
}

fn record(f: impl FnOnce(&mut Metrics)) {
    let _ = ACTIVE.try_with(|metrics| f(&mut metrics.lock().unwrap_or_else(|e| e.into_inner())));
}

#[derive(Clone, Copy)]
pub(crate) enum Phase {
    WalkThrottleSleep,
    Executor,
    Backoff,
    Checkpoint,
    Merge,
    StorageLock,
    WalCsv,
    CalendarProjection,
    CoordinatorRpc,
    #[cfg(test)]
    KisGateway,
}

/// Drop records failures and cancellation as well as successful operations.
pub(crate) struct Timer {
    start: Instant,
    phase: Phase,
}
pub(crate) fn timer(phase: Phase) -> Timer {
    Timer {
        start: Instant::now(),
        phase,
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        let ms = self.start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        record(|m| {
            let counter = match self.phase {
                Phase::WalkThrottleSleep => &mut m.walk_throttle_sleep_ms,
                Phase::Executor => &mut m.executor_ms,
                Phase::Backoff => &mut m.backoff_ms,
                Phase::Checkpoint => &mut m.checkpoint_ms,
                Phase::Merge => &mut m.merge_ms,
                Phase::StorageLock => &mut m.storage_lock_ms,
                Phase::WalCsv => &mut m.wal_csv_ms,
                Phase::CalendarProjection => &mut m.calendar_projection_ms,
                Phase::CoordinatorRpc => &mut m.coordinator_rpc_ms,
                #[cfg(test)]
                Phase::KisGateway => &mut m.kis_gateway_ms,
            };
            *counter = counter.saturating_add(ms);
        });
    }
}

pub(crate) fn retry_wait(wait: std::time::Duration, window_rejected: bool) {
    let ms = wait.as_millis().min(u128::from(u64::MAX)) as u64;
    record(|m| {
        m.retry_wait_requested_ms = m.retry_wait_requested_ms.saturating_add(ms);
        if window_rejected {
            m.window_rejected_wait_ms = m.window_rejected_wait_ms.saturating_add(ms);
        }
    });
}

pub(crate) fn execution(kis: bool) {
    record(|m| {
        if kis {
            m.kis_executions = m.kis_executions.saturating_add(1)
        } else {
            m.ls_executions = m.ls_executions.saturating_add(1)
        }
    });
}
#[cfg(test)]
pub(crate) fn kis_request() {
    record(|m| m.kis_gateway_requests = m.kis_gateway_requests.saturating_add(1));
}
pub(crate) fn rpc_attempt() {
    record(|m| m.coordinator_rpc_attempts = m.coordinator_rpc_attempts.saturating_add(1));
}
pub(crate) fn unobserved() {
    record(|m| m.coordinator_unobserved = m.coordinator_unobserved.saturating_add(1));
}

/// Count entered waits; elapsed time includes cancellation, not requested delay.
pub(crate) fn walk_throttle_wait() -> Timer {
    record(|m| m.walk_throttle_retries = m.walk_throttle_retries.saturating_add(1));
    timer(Phase::WalkThrottleSleep)
}

pub(crate) fn coordinator_http_5xx() {
    record(|m| m.coordinator_http_5xx = m.coordinator_http_5xx.saturating_add(1));
}

/// Only bounded classifier labels enter metrics; never retain raw error text.
pub(crate) fn updater_error(class: &str, retry_after: Option<u64>) {
    record(|m| {
        let count = match class {
            "storage_pending" => &mut m.updater_error_storage_pending,
            "generation_busy" => &mut m.updater_error_generation_busy,
            "recovery_conflict" => &mut m.updater_error_recovery_conflict,
            "basis_mismatch" => &mut m.updater_error_basis_mismatch,
            "provider_global" => &mut m.updater_error_provider_global,
            "provider_response_invalid" => &mut m.updater_error_provider_response_invalid,
            "provider_transient" => &mut m.updater_error_provider_transient,
            "credential_unavailable" => &mut m.updater_error_credential_unavailable,
            "nonpositive_price" => &mut m.updater_error_nonpositive_price,
            "provider_empty" => &mut m.updater_error_provider_empty,
            "integrity_rejected" => &mut m.updater_error_integrity_rejected,
            _ => &mut m.updater_error_other,
        };
        *count = count.saturating_add(1);
        let bucket = match retry_after {
            None => &mut m.retry_after_absent,
            Some(0) => &mut m.retry_after_zero,
            Some(1..=60) => &mut m.retry_after_1_60s,
            Some(61..=300) => &mut m.retry_after_61_300s,
            Some(_) => &mut m.retry_after_over_300s,
        };
        *bucket = bucket.saturating_add(1);
        m.max_retry_after_s = m.max_retry_after_s.max(retry_after.unwrap_or(0));
    });
}

/// Metadata only. Missing/unreadable is None, never a fabricated zero byte file.
pub(crate) fn state_file_bytes(root: &str) -> Option<u64> {
    std::fs::metadata(super::update_state_path(root))
        .ok()
        .map(|m| m.len())
}

pub(crate) fn early_exit(reason_code: &'static str) {
    tracing::info!(event = "us_update_early_exit", schema = 1, reason_code);
}

// Observation only: this flag never grants or denies the shared UPDATE_RUNNING gate.
// A false sample cannot identify the owner during task startup/teardown; keep
// that case generic instead of attributing it to an incremental run.
pub(crate) static DAILY_RETRY_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(crate) struct DailyRetryObservation;
impl DailyRetryObservation {
    pub(crate) fn start() -> Self {
        DAILY_RETRY_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
        Self
    }
}
impl Drop for DailyRetryObservation {
    fn drop(&mut self) {
        DAILY_RETRY_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

pub(crate) fn trigger_skipped(trigger: &'static str, daily_retry_active: bool) {
    let reason_code = if daily_retry_active {
        "daily_retry_running"
    } else {
        "shared_update_running"
    };
    tracing::info!(
        event = "us_update_trigger_skipped",
        schema = 1,
        trigger,
        reason_code
    );
}

/// Once per decoded logical response (not per idempotent HTTP retry).
pub(crate) fn coordinator(
    tr: &str,
    attempts: u32,
    queue_ms: Option<u64>,
    broker_ms: Option<u64>,
    result: &str,
) {
    record(|m| {
        let count = match result {
            "success" => &mut m.coordinator_result_success,
            "throttle" => &mut m.coordinator_result_throttle,
            "http_5xx" => &mut m.coordinator_result_http_5xx,
            "transport_error" => &mut m.coordinator_result_transport_error,
            "queued_outside_window" => &mut m.coordinator_result_queued_outside_window,
            _ => &mut m.coordinator_result_other,
        };
        *count = count.saturating_add(1);
        m.coordinator_responses = m.coordinator_responses.saturating_add(1);
        match (queue_ms, broker_ms) {
            (Some(q), Some(b)) => {
                m.last_attempt_permit_ms = m.last_attempt_permit_ms.saturating_add(q);
                m.last_attempt_broker_ms = m.last_attempt_broker_ms.saturating_add(b);
            }
            _ => m.coordinator_timing_missing = m.coordinator_timing_missing.saturating_add(1),
        }
        match tr {
            "g3203" => {
                m.g3203_sends_reported = m.g3203_sends_reported.saturating_add(u64::from(attempts))
            }
            "g3204" => {
                m.g3204_sends_reported = m.g3204_sends_reported.saturating_add(u64::from(attempts))
            }
            _ => (),
        }
    });
}

pub(crate) async fn scope<T>(future: impl Future<Output = T>) -> (T, Metrics) {
    let metrics = Arc::new(Mutex::new(Metrics::default()));
    let started = Instant::now();
    let result = ACTIVE.scope(metrics.clone(), future).await;
    let mut value = metrics.lock().unwrap_or_else(|e| e.into_inner()).clone();
    value.elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    (result, value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn calreplay_generation_busy_has_its_own_error_label() {
        let ((), metrics) = scope(async {
            updater_error("generation_busy", None);
        })
        .await;
        assert_eq!(metrics.updater_error_generation_busy, 1);
        assert_eq!(metrics.updater_error_other, 0);
        assert_eq!(metrics.updater_error_storage_pending, 0);
        assert_eq!(metrics.retry_after_absent, 1);
    }

    #[tokio::test]
    async fn cal0_error_buckets_results_and_saturation() {
        let ((), m) = scope(async {
            for retry in [
                None,
                Some(0),
                Some(1),
                Some(60),
                Some(61),
                Some(300),
                Some(301),
                Some(u64::MAX),
            ] {
                updater_error("provider_transient", retry);
            }
            for class in [
                "storage_pending",
                "recovery_conflict",
                "basis_mismatch",
                "provider_global",
                "credential_unavailable",
                "provider_response_invalid",
                "nonpositive_price",
                "provider_empty",
                "integrity_rejected",
                "private-unknown-error",
            ] {
                updater_error(class, None);
            }
            for result in [
                "success",
                "throttle",
                "http_5xx",
                "transport_error",
                "queued_outside_window",
                "private-unknown-result",
            ] {
                coordinator(
                    "g3204",
                    1,
                    Some(i64::MAX as u64),
                    Some(i64::MAX as u64),
                    result,
                );
            }
            record(|m| {
                m.kis_gateway_requests = u64::MAX;
                m.coordinator_rpc_attempts = u64::MAX;
            });
            kis_request();
            rpc_attempt();
        })
        .await;
        assert_eq!(
            (
                m.retry_after_absent,
                m.retry_after_zero,
                m.retry_after_1_60s,
                m.retry_after_61_300s,
                m.retry_after_over_300s
            ),
            (11, 1, 2, 2, 2)
        );
        assert_eq!(m.max_retry_after_s, u64::MAX);
        assert_eq!(m.updater_error_provider_transient, 8);
        let value = serde_json::to_value(&m).unwrap();
        for class in [
            "storage_pending",
            "recovery_conflict",
            "basis_mismatch",
            "provider_global",
            "credential_unavailable",
            "provider_response_invalid",
            "nonpositive_price",
            "provider_empty",
            "integrity_rejected",
            "other",
        ] {
            assert_eq!(value[format!("updater_error_{class}")], 1);
        }
        for result in [
            "success",
            "throttle",
            "http_5xx",
            "transport_error",
            "queued_outside_window",
            "other",
        ] {
            assert_eq!(value[format!("coordinator_result_{result}")], 1);
        }
        assert_eq!(m.coordinator_responses, 6);
        assert_eq!(
            (m.last_attempt_permit_ms, m.last_attempt_broker_ms),
            (u64::MAX, u64::MAX)
        );
        assert_eq!(
            (m.kis_gateway_requests, m.coordinator_rpc_attempts),
            (u64::MAX, u64::MAX)
        );
        assert!(!value.to_string().contains("private-unknown"));
    }

    #[tokio::test]
    async fn cal0_walk_page_retry_wait_is_separate_and_counted_for_both_trs() {
        use crate::ls_rest::LsAuth;
        use std::sync::atomic::{AtomicUsize, Ordering};
        for minute in [false, true] {
            let calls = Arc::new(AtomicUsize::new(0));
            let seen = calls.clone();
            let router = axum::Router::new().route("/v2/execute", axum::routing::post(move || {
                let seen = seen.clone();
                async move {
                    let throttled = seen.fetch_add(1, Ordering::SeqCst) == 0;
                    axum::Json(serde_json::json!({
                        "status":200, "headers":{}, "attempts":1,
                        "payload":if throttled { serde_json::json!({"rsp_cd":"IGW00201","rsp_msg":"rate limit"}) }
                            else { serde_json::json!({"rsp_cd":"00000","g3203OutBlock":{},"g3204OutBlock":{},"g3203OutBlock1":[],"g3204OutBlock1":[]}) },
                        "result":if throttled {"throttle"}else{"success"},
                        "queue_wait_ms":0, "broker_wait_ms":0, "outcome_unknown":false,"error":null
                    }))
                }
            }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let client =
                LsAuth::test_fixture_at(&format!("http://{}", listener.local_addr().unwrap()));
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            let (result, m) = scope(async {
                if minute {
                    client
                        .fetch_overseas_minute_chart(
                            "82", "TEST", 1, "20260901", "20260902", 2, None, None,
                        )
                        .await
                } else {
                    client
                        .fetch_overseas_daily_chart(
                            "82", "TEST", "D", "20260901", "20260902", 2, None,
                        )
                        .await
                }
            })
            .await;
            server.abort();
            let _ = server.await;
            result.unwrap();
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            assert_eq!(m.walk_throttle_retries, 1);
            assert!(m.walk_throttle_sleep_ms >= 250, "{m:?}");
            assert_eq!(
                (m.coordinator_result_throttle, m.coordinator_result_success),
                (1, 1)
            );
            assert_eq!(m.g3203_sends_reported + m.g3204_sends_reported, 2);
        }
    }

    #[test]
    fn cal0_skip_and_early_exit_have_distinct_bounded_reason_codes() {
        let events = capture::Events::default();
        tracing::subscriber::with_default(events.subscriber(), || {
            trigger_skipped("scheduled_et", true);
            trigger_skipped("external", false);
            early_exit("ledger_admission_pending");
            early_exit("bad_target_date");
        });
        let values = events.0.lock().unwrap();
        assert_eq!(values.len(), 4);
        assert_eq!(values[0]["event"], "us_update_trigger_skipped");
        assert_eq!(values[0]["trigger"], "scheduled_et");
        assert_eq!(values[0]["reason_code"], "daily_retry_running");
        assert_eq!(values[1]["reason_code"], "shared_update_running");
        assert_eq!(values[2]["event"], "us_update_early_exit");
        assert_eq!(values[2]["reason_code"], "ledger_admission_pending");
        assert_eq!(values[3]["reason_code"], "bad_target_date");
        assert!(values.iter().all(|v| v["schema"] == 1));
    }

    #[tokio::test]
    async fn cal0_scopes_are_isolated_and_last_attempt_times_are_not_totals() {
        let (((), left), ((), right)) = tokio::join!(
            scope(async {
                coordinator("g3204", 3, Some(1100), Some(25), "success");
                tokio::task::yield_now().await;
                execution(false);
            }),
            scope(async {
                coordinator("g3203", 1, None, None, "other");
                execution(true);
            })
        );
        assert_eq!(
            (left.g3204_sends_reported, left.g3203_sends_reported),
            (3, 0)
        );
        assert_eq!(
            (left.last_attempt_permit_ms, left.last_attempt_broker_ms),
            (1100, 25)
        );
        assert_eq!((left.ls_executions, left.kis_executions), (1, 0));
        assert_eq!(
            (right.g3203_sends_reported, right.g3204_sends_reported),
            (1, 0)
        );
        assert_eq!(right.coordinator_timing_missing, 1);
        assert_eq!((right.ls_executions, right.kis_executions), (0, 1));
    }

    #[tokio::test]
    async fn cal0_cancelled_waits_are_recorded_without_logging_payloads() {
        let (result, metrics) = scope(async {
            tokio::time::timeout(std::time::Duration::from_millis(25), async {
                let _timer = timer(Phase::CoordinatorRpc);
                rpc_attempt();
                std::future::pending::<()>().await;
            })
            .await
        })
        .await;
        assert!(result.is_err());
        assert!(metrics.coordinator_rpc_ms >= 15);
        assert_eq!(metrics.coordinator_rpc_attempts, 1);
        assert_eq!(metrics.coordinator_responses, 0);
        let json = serde_json::to_value(metrics).unwrap();
        assert!(json.as_object().unwrap().values().all(|v| v.is_u64()));
    }
    #[tokio::test]
    async fn cal0_coordinator_loopback_keeps_retries_separate_from_physical_sends() {
        use crate::ls_coordinator::{Client, Continuation, ExecuteInput};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let seen = Arc::new(AtomicUsize::new(0));
        let counter = seen.clone();
        let router = axum::Router::new().route(
            "/v2/execute",
            axum::routing::post(move || {
                let counter = counter.clone();
                async move {
                    if counter.fetch_add(1, Ordering::Relaxed) == 0 {
                        return (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            "{}".to_string(),
                        );
                    }
                    (
                        axum::http::StatusCode::OK,
                        serde_json::json!({
                            "status":200,"headers":{},"payload":{},"attempts":3,
                            "queue_wait_ms":11,"broker_wait_ms":5,"result":"success",
                            "outcome_unknown":false,"error":null
                        })
                        .to_string(),
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::test_fixture(format!("http://{}", listener.local_addr().unwrap()));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let body = serde_json::json!({"g3204InBlock":{"gubun":"2"}});
        let (result, metrics) = scope(client.execute(ExecuteInput {
            tr: "g3204",
            lane: "background-repair/backfill",
            cursor: "",
            work_unit: "cal0-synthetic",
            body: &body,
            continuation: Continuation::new("", false),
            execution_window: None,
            max_physical_attempts: Some(3),
        }))
        .await;
        result.unwrap();
        server.abort();
        let _ = server.await;
        assert_eq!(seen.load(Ordering::Relaxed), 2);
        assert_eq!(metrics.coordinator_rpc_attempts, 2);
        assert_eq!(metrics.coordinator_responses, 1);
        assert_eq!(metrics.coordinator_http_5xx, 1);
        assert_eq!(metrics.coordinator_result_success, 1);
        assert_eq!(metrics.g3204_sends_reported, 3);
        assert_eq!(
            (
                metrics.last_attempt_permit_ms,
                metrics.last_attempt_broker_ms
            ),
            (11, 5)
        );
        assert!(metrics.coordinator_rpc_ms >= 100);
    }
}

#[cfg(test)]
pub(crate) mod capture {
    use super::*;
    use serde_json::{Map, Value};
    use tracing_subscriber::{layer::Context, prelude::*, Layer};

    #[derive(Clone, Default)]
    pub(crate) struct Events(pub Arc<Mutex<Vec<Map<String, Value>>>>);
    struct Fields(Map<String, Value>);
    impl tracing::field::Visit for Fields {
        fn record_str(&mut self, f: &tracing::field::Field, v: &str) {
            self.0.insert(f.name().into(), Value::from(v));
        }
        fn record_u64(&mut self, f: &tracing::field::Field, v: u64) {
            self.0.insert(f.name().into(), Value::from(v));
        }
        fn record_i64(&mut self, f: &tracing::field::Field, v: i64) {
            self.0.insert(f.name().into(), Value::from(v));
        }
        fn record_bool(&mut self, f: &tracing::field::Field, v: bool) {
            self.0.insert(f.name().into(), Value::from(v));
        }
        fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
            self.0
                .insert(f.name().into(), Value::from(format!("{v:?}")));
        }
    }
    impl<S: tracing::Subscriber> Layer<S> for Events {
        fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
            let mut fields = Fields(Map::new());
            event.record(&mut fields);
            if fields
                .0
                .get("event")
                .and_then(Value::as_str)
                .is_some_and(|e| e.starts_with("us_update_"))
            {
                self.0.lock().unwrap().push(fields.0);
            }
        }
    }
    impl Events {
        pub(crate) fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync {
            tracing_subscriber::registry().with(self.clone())
        }
    }
}

pub(super) fn checkpoint_write(bytes: usize) {
    record(|m| {
        m.checkpoint_bytes += bytes as u64;
        m.checkpoint_writes += 1;
    });
}

pub(super) fn pages(count: u32) {
    record(|m| m.ls_pages += u64::from(count));
}
pub(super) fn inflight(count: usize) {
    record(|m| m.peak_inflight = m.peak_inflight.max(count as u64));
}
