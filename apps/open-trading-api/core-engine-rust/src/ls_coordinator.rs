//! Client for the provider-wide LS REST coordinator.
//!
//! `LsAuth`'s old `pace_gate` protects one Rust process only. The coordinator is
//! the shared pre-send boundary for Rust, Go and Python callers; production sets
//! `LS_COORDINATOR_URL`, and a configured coordinator fails closed rather than
//! silently bypassing it.
//!
//! B2 follow-up: paged LS requests can carry the broker response `tr_cont_key`
//! separately from the body cursor used for scheduling. Dropping that key (or
//! inventing it from an unrelated CTS field) was rejected because LS requires the
//! exact previous response key when the next request sends `tr_cont=Y`.
//! N1 additionally preserves the coordinator's exact payload token and rejects
//! response-body read failures; a missing body is never synthesized as empty JSON.
//! N14-D binds confirmed background W/M/Y requests to a capability-negotiated,
//! HMAC-covered ET weekend window. Missing window fields fail before transport.

use anyhow::{anyhow, Context, Result};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value};
use sha2::Sha256;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

/// Signed as part of the exact `/v2/execute` JSON and therefore also bound to
/// the coordinator's request fingerprint.  Epoch seconds are absolute UTC;
/// the ET calendar that creates these bounds lives only in
/// `weekend_period_queue`.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct ExecutionWindow {
    pub start_utc: i64,
    pub end_utc: i64,
}

/// Shared `/v2/capabilities` observation. Guarded by a std mutex that is never
/// held across an `.await`: the refresh runs in its own spawned task so a
/// caller future that is no longer polled cannot strand its peers (BT #137).
#[derive(Debug, Default)]
struct HealthCache {
    cached: Option<(tokio::time::Instant, Value)>,
    generation: u64,
    refreshing: Option<Arc<tokio::sync::Notify>>,
}

/// Clears `refreshing` and wakes waiters even if the refresh task panics or is
/// aborted (runtime shutdown).
struct RefreshGuard {
    cache: Arc<std::sync::Mutex<HealthCache>>,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache
                .refreshing
                .as_ref()
                .is_some_and(|n| Arc::ptr_eq(n, &self.notify))
            {
                cache.refreshing = None;
            }
        }
        self.notify.notify_waiters();
    }
}

fn health_keys(value: &Value, tr: &str) -> Option<usize> {
    if value["key_pool"] != "v1" {
        return None;
    }
    let healthy = value["trs"][tr]["healthy_keys"].as_u64()?;
    let unique = value["trs"][tr]["unique_keys"].as_u64()?;
    Some(healthy.min(unique).min(64) as usize)
}

#[derive(Debug, Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
    caller: String,
    secret: Arc<Vec<u8>>,
    sequence: Arc<AtomicU64>,
    // Tokio's monotonic clock: identical to std time in production, while
    // paused-clock tests can place the 1s TTL boundary deterministically.
    collection_health: Arc<std::sync::Mutex<HealthCache>>,
    /// Data root whose shutdown gate ends transport retries. `None` (tests,
    /// tools) never waits on or consults a gate.
    shutdown_root: Option<String>,
}

/// One coordinator request's LS continuation headers. Keeping the broker key
/// and the Y/N switch together prevents a caller from shifting positional
/// arguments and keeps transport method signatures bounded.
#[derive(Debug, Clone, Copy)]
pub struct Continuation<'a> {
    key: &'a str,
    enabled: bool,
}

pub(crate) struct ExecuteInput<'a> {
    pub(crate) tr: &'a str,
    pub(crate) lane: &'a str,
    pub(crate) cursor: &'a str,
    pub(crate) work_unit: &'a str,
    pub(crate) body: &'a Value,
    pub(crate) continuation: Continuation<'a>,
    pub(crate) execution_window: Option<ExecutionWindow>,
    pub(crate) max_physical_attempts: Option<u8>,
}

impl<'a> Continuation<'a> {
    pub fn new(key: &'a str, enabled: bool) -> Self {
        Self { key, enabled }
    }
}

// Canonical and N1 US equity period ingesters set this task-local context. It is
// serialized inside the signed request; merely using g3204 cannot opt out.
tokio::task_local! { static US_EQUITY_PERIOD: bool; }
pub(crate) async fn us_equity_period_scope<F: std::future::Future>(future: F) -> F::Output {
    US_EQUITY_PERIOD.scope(true, future).await
}
fn us_equity_period() -> bool {
    US_EQUITY_PERIOD.try_with(|v| *v).unwrap_or(false)
}
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Debug, Clone, Serialize)]
struct ExecuteRequest<'a> {
    request_id: &'a str,
    caller: &'a str,
    tr: &'a str,
    lane: &'a str,
    logical_work_id: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    cursor: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    continuation_key: &'a str,
    profile: &'a str,
    continuation: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution_window: Option<ExecutionWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_physical_attempts: Option<u8>,
    #[serde(skip_serializing_if = "is_false")]
    confirmed_us_equity_period: bool,
    body: &'a Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExecuteResponse {
    pub status: u16,
    pub headers: std::collections::HashMap<String, String>,
    /// Exact JSON token carried in the coordinator `payload` member. The parsed
    /// Consumers may parse it independently; this byte representation is the
    /// audit hash target and must not be reconstructed from the parsed value.
    pub raw_payload: String,
    pub sent_at: String,
    pub attempts: u32,
    pub result: String,
    pub outcome_unknown: bool,
    pub error: Option<String>,
}

/// A key-local authentication failure must survive anyhow context without the
/// broker's raw 401/403 text turning it into a provider-wide outage.
#[derive(Debug, thiserror::Error)]
#[error("credential_unavailable")]
pub(crate) struct CredentialUnavailable {
    pub(crate) all_eligible_unavailable: bool,
}

#[derive(Debug, Deserialize)]
struct ExecuteResponseWire {
    #[serde(default)]
    all_eligible_unavailable: bool,
    #[serde(default, deserialize_with = "optional_timing_ms")]
    queue_wait_ms: Option<u64>,
    #[serde(default, deserialize_with = "optional_timing_ms")]
    broker_wait_ms: Option<u64>,
    status: u16,
    headers: std::collections::HashMap<String, String>,
    payload: Box<RawValue>,
    #[serde(default)]
    sent_at: String,
    #[serde(default)]
    attempts: u32,
    result: String,
    outcome_unknown: bool,
    error: Option<String>,
}

// Diagnostics must never turn a valid broker result into a provider failure.
fn optional_timing_ms<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(Value::deserialize(d)?.as_u64())
}

impl TryFrom<ExecuteResponseWire> for ExecuteResponse {
    type Error = serde_json::Error;

    fn try_from(wire: ExecuteResponseWire) -> Result<Self, Self::Error> {
        let raw_payload = wire.payload.get().to_string();
        let _: Value = serde_json::from_str(&raw_payload)?;
        Ok(Self {
            status: wire.status,
            headers: wire.headers,
            raw_payload,
            sent_at: wire.sent_at,
            attempts: wire.attempts,
            result: wire.result,
            outcome_unknown: wire.outcome_unknown,
            error: wire.error,
        })
    }
}

impl Client {
    #[cfg(test)]
    pub(crate) fn test_fixture(base: String) -> Self {
        Self {
            base,
            http: reqwest::Client::new(),
            caller: "fixture".into(),
            secret: Arc::new(vec![b'x'; 32]),
            sequence: Arc::new(AtomicU64::new(0)),
            collection_health: Default::default(),
            shutdown_root: None,
        }
    }

    pub(crate) fn with_shutdown_root(mut self, root: String) -> Self {
        self.shutdown_root = Some(root);
        self
    }

    /// Back off before the next transport attempt. Returns false when shutdown
    /// began, so the caller returns the transport/5xx error it already has; the
    /// request was sent, so no shutdown-typed error may replace that outcome.
    async fn retry_backoff(&self, attempt: u8) -> bool {
        let delay = coordinator_retry_delay(u32::from(attempt));
        let Some(root) = &self.shutdown_root else {
            tokio::time::sleep(delay).await;
            return true;
        };
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            return false;
        }
        tokio::select! {
            _ = crate::candle_store::collection_gate::wait_for_shutdown(root) => false,
            _ = tokio::time::sleep(delay) => true,
        }
    }

    pub fn from_env() -> Option<Self> {
        Self::from_env_for(
            None,
            "LS_COORDINATOR_AUTH_SECRET_FILE",
            "/run/secrets/ls_coordinator_core_engine",
        )
    }

    /// Construct a separately authenticated coordinator principal on the same
    /// network endpoint. Track E ingestion uses this instead of relabeling the
    /// broad core-engine principal, so the server can enforce a narrow TR/lane
    /// allowlist before any broker request is admitted.
    pub fn from_env_for(
        caller_override: Option<&str>,
        secret_env: &str,
        default_secret_path: &str,
    ) -> Option<Self> {
        let base = std::env::var("LS_COORDINATOR_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())?;
        let caller = caller_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                std::env::var("LS_COORDINATOR_CALLER")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| "core-engine".to_string());
        let secret_path = std::env::var(secret_env)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| default_secret_path.to_string());
        let secret = std::fs::read(secret_path).ok()?;
        let secret = secret
            .into_iter()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect::<Vec<_>>();
        if secret.len() < 32 {
            return None;
        }
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .expect("LS coordinator HTTP client");
        Some(Self {
            base,
            http,
            caller,
            secret: Arc::new(secret),
            sequence: Arc::new(AtomicU64::new(0)),
            collection_health: Default::default(),
            shutdown_root: None,
        })
    }

    /// MK-2: dynamic, per-TR health; errors/old coordinators close admission.
    pub(crate) async fn healthy_collection_keys(&self, tr: &str) -> usize {
        self.collection_key_health(tr).await.unwrap_or(0)
    }

    /// Status-source selection must distinguish a failed observation from a
    /// confirmed zero. MK-2 admission still treats both as zero above.
    pub(crate) async fn collection_key_health(&self, tr: &str) -> Option<usize> {
        // Shared across cloned clients and both TRs. Coalesce concurrent refreshes
        // and cache errors as zero health, without probing through /execute.
        let (notify, seen_gen) = {
            let mut cache = self.collection_health.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, value)) = cache.cached.as_ref() {
                if at.elapsed() < std::time::Duration::from_secs(1) {
                    return health_keys(value, tr);
                }
            }
            let seen_gen = cache.generation;
            let notify = match cache.refreshing.clone() {
                Some(notify) => notify,
                None => {
                    let notify = Arc::new(tokio::sync::Notify::new());
                    cache.refreshing = Some(notify.clone());
                    let task_cache = self.collection_health.clone();
                    let task_notify = notify.clone();
                    let http = self.http.clone();
                    let url = format!("{}/v2/capabilities", self.base);
                    tokio::spawn(async move {
                        let _guard = RefreshGuard {
                            cache: task_cache.clone(),
                            notify: task_notify.clone(),
                        };
                        let value = match http
                            .get(url)
                            .timeout(std::time::Duration::from_secs(2))
                            .send()
                            .await
                        {
                            Ok(response) if response.status().is_success() => {
                                response.json::<Value>().await.unwrap_or(Value::Null)
                            }
                            _ => Value::Null,
                        };
                        let mut cache = task_cache.lock().unwrap_or_else(|e| e.into_inner());
                        cache.cached = Some((tokio::time::Instant::now(), value));
                        cache.generation = cache.generation.wrapping_add(1);
                        // Clear the in-flight marker in the same critical section as the
                        // result, so a peer never sees a new generation with `refreshing`
                        // still set. The guard stays as the panic/abort safety net.
                        if cache.refreshing.as_ref().is_some_and(|n| Arc::ptr_eq(n, &task_notify)) {
                            cache.refreshing = None;
                        }
                    });
                    notify
                }
            };
            (notify, seen_gen)
        };
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        // Re-check after registering so a refresh finishing in between is not lost.
        let done = {
            let cache = self.collection_health.lock().unwrap_or_else(|e| e.into_inner());
            cache.generation != seen_gen || cache.refreshing.is_none()
        };
        if !done {
            notified.await;
        }
        let cache = self.collection_health.lock().unwrap_or_else(|e| e.into_inner());
        if cache.generation == seen_gen {
            return None;
        }
        health_keys(&cache.cached.as_ref()?.1, tr)
    }

    /// Last observed health without awaiting a refresh. The 30-second update
    /// tick uses this to avoid launching a retry whose pool is known closed.
    pub(crate) fn cached_collection_key_health(&self, tr: &str) -> Option<usize> {
        let cache = self.collection_health.lock().unwrap_or_else(|e| e.into_inner());
        let (at, value) = cache.cached.as_ref()?;
        // A zero older than the tick period is not evidence that the pool is
        // still closed; let the caller retry and re-observe instead.
        if at.elapsed() > std::time::Duration::from_secs(
            crate::us_candle_store::MINUTE_HEALTH_RECHECK_SECONDS,
        ) {
            return None;
        }
        health_keys(value, tr)
    }

    #[cfg(test)]
    pub(crate) async fn test_age_collection_health(&self, age: std::time::Duration) {
        let mut cache = self.collection_health.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, value)) = cache.cached.take() {
            cache.cached = Some((tokio::time::Instant::now() - age, value));
        }
    }

    pub(crate) async fn execute(&self, input: ExecuteInput<'_>) -> Result<ExecuteResponse> {
        let ExecuteInput {
            tr,
            lane,
            cursor,
            work_unit,
            body,
            continuation,
            execution_window,
            max_physical_attempts,
        } = input;
        let request_id = format!(
            "{}-{}-{}",
            self.caller,
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
            self.sequence.fetch_add(1, Ordering::Relaxed),
        );
        let request = ExecuteRequest {
            confirmed_us_equity_period: us_equity_period(),
            request_id: &request_id,
            caller: &self.caller,
            tr,
            lane,
            logical_work_id: work_unit,
            cursor,
            continuation_key: continuation.key,
            profile: "prod",
            continuation: continuation.enabled,
            execution_window,
            max_physical_attempts,
            body,
        };
        let encoded = serde_json::to_vec(&request).context("LS coordinator execute encode")?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret)
            .map_err(|_| anyhow!("LS coordinator HMAC secret invalid"))?;
        mac.update(&encoded);
        let signature = hex::encode(mac.finalize().into_bytes());
        use crate::us_candle_store::update_metrics as metrics;
        let _rpc_timer = metrics::timer(metrics::Phase::CoordinatorRpc);
        let transport_attempts = max_physical_attempts.unwrap_or(3).clamp(1, 3);
        for attempt in 1..=transport_attempts {
            metrics::rpc_attempt();
            let sent = self
                .http
                .post(format!("{}/v2/execute", self.base))
                .header("content-type", "application/json")
                .header("X-LS-Signature", &signature)
                .body(encoded.clone())
                .send()
                .await;
            let response = match sent {
                Ok(response) => response,
                Err(error) if attempt < transport_attempts => {
                    metrics::unobserved();
                    if !self.retry_backoff(attempt).await {
                        return Err(error).context("LS coordinator execute");
                    }
                    tracing::warn!("LS coordinator execute retry {attempt}: {error}");
                    continue;
                }
                Err(error) => {
                    metrics::unobserved();
                    return Err(error).context("LS coordinator execute");
                }
            };
            let status = response.status();
            if status.is_server_error() {
                metrics::coordinator_http_5xx();
            }
            let text = response
                .text()
                .await
                .context("LS coordinator execute response body")?;
            if status.is_server_error()
                && attempt < transport_attempts
                && self.retry_backoff(attempt).await
            {
                continue;
            }
            if !status.is_success() {
                return Err(anyhow!(
                    "LS coordinator v2 rejected {tr}: status={status} body={}",
                    text.chars().take(240).collect::<String>()
                ));
            }
            let wire: ExecuteResponseWire =
                serde_json::from_str(&text).context("LS coordinator execute json")?;
            metrics::coordinator(
                tr,
                wire.attempts,
                wire.queue_wait_ms,
                wire.broker_wait_ms,
                &wire.result,
            );
            if wire.result == "credential_unavailable" {
                return Err(CredentialUnavailable {
                    all_eligible_unavailable: wire.all_eligible_unavailable,
                }
                .into());
            }
            let parsed =
                ExecuteResponse::try_from(wire).context("LS coordinator execute payload json")?;
            if parsed.result == "queued_outside_window" {
                return Err(anyhow!("queued_outside_window"));
            }
            if parsed.outcome_unknown {
                return Err(anyhow!(
                    "LS {tr} outcome_unknown after central send: {}",
                    parsed.result
                ));
            }
            return Ok(parsed);
        }
        Err(anyhow!("LS coordinator execute retries exhausted for {tr}"))
    }

}

/// Bounded exponential retry with per-process/time jitter. This only retries
/// coordinator admission; it never resends an already-issued broker request.
fn coordinator_retry_delay(attempt: u32) -> std::time::Duration {
    let exponent = attempt.saturating_sub(1).min(5);
    let base_ms = (200u64.saturating_mul(1u64 << exponent)).min(3_200);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as u64;
    let jitter_percent = 80 + nanos % 41;
    std::time::Duration::from_millis(base_ms * jitter_percent / 100)
}

#[cfg(test)]
mod tests {
    use super::{
        coordinator_retry_delay, ExecuteRequest, ExecuteResponse,
        ExecuteResponseWire,
    };
    use serde_json::json;

    #[tokio::test]
    async fn bt137_collection_key_health_unpolled_caller_does_not_deadlock_peers() {
        use super::*;
        use std::future::Future;
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let arrived = Arc::new(tokio::sync::Notify::new());
        let (seen, held, here) = (requests.clone(), gate.clone(), arrived.clone());
        let app = axum::Router::new().route(
            "/v2/capabilities",
            axum::routing::get(move || {
                let (seen, held, here) = (seen.clone(), held.clone(), here.clone());
                async move {
                    seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    here.notify_one();
                    held.notified().await;
                    axum::Json(json!({"key_pool":"v1","trs":{
                        "g3204":{"healthy_keys":3,"unique_keys":3},
                        "t1405":{"healthy_keys":2,"unique_keys":3}}}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::test_fixture(format!("http://{}", listener.local_addr().unwrap()));
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        // Caller A is polled once and then never again (an unpolled
        // FuturesUnordered worker); it must not own the refresh.
        let mut a = Box::pin(client.healthy_collection_keys("g3204"));
        assert!(futures::poll!(a.as_mut()).is_pending());
        tokio::time::timeout(std::time::Duration::from_secs(5), arrived.notified())
            .await
            .expect("the refresh request reached the handler");
        gate.notify_one(); // stored permit: releases the handler even before it waits
        let b = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            client.healthy_collection_keys("t1405"),
        )
        .await
        .expect("peer caller must not deadlock behind an unpolled caller");
        assert_eq!(b, 2);
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
        let _: &dyn Future<Output = usize> = &a;
        server.abort();
    }

    #[tokio::test]
    async fn weekday_period_rpc_uses_normal_transport_without_window() {
        use super::*;
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let requests = seen.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(q):axum::Json<Value>| {
            let requests=requests.clone(); async move {
                requests.lock().unwrap().push(q.clone());
                axum::Json(json!({"request_id":q["request_id"],"tr":q["tr"],"status":200,
                    "headers":{},"payload":{"rsp_cd":"00000"},"attempts":1,"result":"success",
                    "retryable":false,"outcome_unknown":false}))
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=Client::test_fixture(format!("http://{}",listener.local_addr().unwrap()));
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        for period in ["3","4","5"] {
            let body=json!({"t8451InBlock":{"shcode":"005930","exchgubun":"U","gubun":period}});
            let result=client.execute(ExecuteInput {tr:"t8451",lane:"background-repair/backfill",
                cursor:"",work_unit:"requested-period",body:&body,
                continuation:Continuation {key:"",enabled:false},execution_window:None,max_physical_attempts:Some(1)}).await.unwrap();
            assert_eq!((result.status,result.attempts),(200,1));
        }
        let requests=seen.lock().unwrap();
        assert_eq!(requests.len(),3);
        assert!(requests.iter().all(|q|q["execution_window"].is_null()));
        assert!(requests.iter().all(|q|q["max_physical_attempts"]==1));
        server.abort();
    }

    #[tokio::test]
    async fn rpc_retry_attempts_clamp_to_one_and_three_on_actual_5xx() {
        use super::*;
        for (requested,expected) in [(0,1),(200,3)] {
            let seen=Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
            let calls=seen.clone();
            let app=axum::Router::new().route("/v2/execute",axum::routing::post(move |axum::Json(q):axum::Json<Value>| {
                let calls=calls.clone(); async move {
                    let mut calls=calls.lock().unwrap(); calls.push(q.clone());
                    // A broken upper clamp would reach the fourth send and succeed.
                    if calls.len()>=4 { (axum::http::StatusCode::OK, axum::Json(json!({"request_id":q["request_id"],"tr":q["tr"],"status":200,"payload":{},"attempts":1,"result":"success"}))) }
                    else { (axum::http::StatusCode::SERVICE_UNAVAILABLE,axum::Json(json!({"error":"synthetic_503"}))) }
                }
            }));
            let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let client=Client::test_fixture(format!("http://{}",listener.local_addr().unwrap()));
            let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
            let body=json!({"g3204InBlock":{"shcode":"AAPL"}});
            let result=client.execute(ExecuteInput {tr:"g3204",lane:"background-repair/backfill",cursor:"",work_unit:"clamp",
                body:&body,continuation:Continuation{key:"",enabled:false},execution_window:None,max_physical_attempts:Some(requested)}).await;
            assert!(result.is_err());
            let calls=seen.lock().unwrap();
            assert_eq!(calls.len(),expected);
            assert!(calls.iter().all(|q|q==&calls[0]), "transport retries retain authenticated request identity");
            server.abort();
        }
    }

    #[tokio::test]
    async fn execute_stops_retry_loop_immediately_on_shutdown() {
        use super::*;
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move || {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({"error":"synthetic_503"})))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let root = crate::test_temp::TestTempDir::new("ls-shutdown-retry");
        let root = root.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_str().unwrap().to_string();
        let client = Client::test_fixture(format!("http://{address}")).with_shutdown_root(root.clone());
        crate::candle_store::collection_gate::begin_shutdown(&root);
        let body = json!({"g3204InBlock":{"shcode":"AAPL"}});
        let started = std::time::Instant::now();
        let error = client
            .execute(ExecuteInput {
                tr: "g3204", lane: "background-repair/backfill", cursor: "", work_unit: "shutdown",
                body: &body, continuation: Continuation::new("", false),
                execution_window: None, max_physical_attempts: Some(3),
            })
            .await
            .unwrap_err();
        server.abort();
        // The request had been sent: the provider outcome is returned, never a
        // shutdown-typed error (that would refund the call budget upstream).
        assert!(!error.is::<crate::candle_store::collection_gate::ShuttingDown>());
        assert!(format!("{error:#}").contains("503"), "{error:#}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }

    #[tokio::test]
    async fn mk1_credential_wire_survives_rpc_and_context() {
        use super::*;
        for all in [false, true] {
            let app = axum::Router::new().route("/v2/execute", axum::routing::post(move || async move {
                axum::Json(json!({"status":401,"headers":{},"payload":{"error":"invalid token"},"attempts":1,"result":"credential_unavailable","all_eligible_unavailable":all,"outcome_unknown":false}))
            }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let client = Client::test_fixture(format!("http://{address}"));
            let body = json!({"t8451InBlock":{}});
            let error = client
                .execute(ExecuteInput {
                    tr: "t8451",
                    lane: "interactive",
                    cursor: "",
                    work_unit: "mk1",
                    body: &body,
                    continuation: Continuation::new("", false),
                    execution_window: None,
                    max_physical_attempts: Some(1),
                })
                .await
                .unwrap_err()
                .context("LS invalid token status=401 outer context");
            assert_eq!(
                error
                    .downcast_ref::<CredentialUnavailable>()
                    .unwrap()
                    .all_eligible_unavailable,
                all
            );
            let classified = crate::candle_store::classify_attempt_error(
                crate::candle_store::UpdateProvider::Ls,
                error,
            );
            assert_eq!(
                classified.kind,
                if all {
                    crate::candle_store::UpdateErrorKind::Global
                } else {
                    crate::candle_store::UpdateErrorKind::Transient
                }
            );
            assert_eq!(
                classified.error_class,
                if all {
                    "provider_global"
                } else {
                    "credential_unavailable"
                }
            );
            server.abort();
        }
    }

    #[test]
    fn retry_delay_is_exponential_jittered_and_bounded() {
        for attempt in 1..=8 {
            let delay = coordinator_retry_delay(attempt).as_millis();
            let exponent = attempt.saturating_sub(1).min(5);
            let base = (200u128 * (1u128 << exponent)).min(3_200);
            assert!((base * 80 / 100..=base * 120 / 100).contains(&delay));
        }
    }

    #[test]
    fn execute_request_keeps_continuation_key_separate_from_body_cursor() {
        let body = json!({"o3101InBlock": {"gubun": ""}});
        let request = ExecuteRequest {
            confirmed_us_equity_period: false,
            request_id: "test-request",
            caller: "core-engine",
            tr: "o3101",
            lane: "live-refresh",
            logical_work_id: "o3101",
            cursor: "",
            continuation_key: "broker-page-key",
            profile: "prod",
            continuation: true,
            execution_window: None,
            max_physical_attempts: None,
            body: &body,
        };
        let encoded = serde_json::to_value(request).expect("serialize execute request");

        assert!(encoded.get("cursor").is_none());
        assert_eq!(encoded["continuation_key"], "broker-page-key");
        assert_eq!(encoded["continuation"], true);
    }


    #[test]
    fn execute_response_preserves_the_exact_payload_token() {
        let wire: ExecuteResponseWire = serde_json::from_str(
            r#"{"status":200,"headers":{},"payload": { "rsp_cd" : "00000", "rows" : [] },"sent_at":"2026-09-04T00:00:00Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}"#,
        )
        .unwrap();
        let response = ExecuteResponse::try_from(wire).unwrap();
        assert_eq!(
            response.raw_payload,
            r#"{ "rsp_cd" : "00000", "rows" : [] }"#
        );
    }
    #[test]
    fn cal0_wire_timings_are_optional_and_never_reconstructed_from_attempt_count() {
        let mut value = serde_json::json!({"status":200,"headers":{},"payload":{},"attempts":3,"result":"success","outcome_unknown":false,"error":null});
        let old: ExecuteResponseWire = serde_json::from_value(value.clone()).unwrap();
        assert_eq!((old.queue_wait_ms, old.broker_wait_ms), (None, None));
        value["queue_wait_ms"] = serde_json::json!(1100);
        value["broker_wait_ms"] = serde_json::json!(25);
        let measured: ExecuteResponseWire = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            (measured.queue_wait_ms, measured.broker_wait_ms),
            (Some(1100), Some(25))
        );
        assert_eq!(ExecuteResponse::try_from(measured).unwrap().attempts, 3);
        value["queue_wait_ms"] = serde_json::json!(-1);
        value["broker_wait_ms"] = serde_json::json!("unavailable");
        let invalid: ExecuteResponseWire = serde_json::from_value(value).unwrap();
        assert_eq!(
            (invalid.queue_wait_ms, invalid.broker_wait_ms),
            (None, None)
        );
    }
}
