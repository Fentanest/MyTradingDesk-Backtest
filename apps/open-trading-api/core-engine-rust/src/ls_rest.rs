//! U11 keeps only the bounded minute reader that returns source evidence.
//! The unused Vec-only interactive wrapper was removed after caller inventory;
//! retaining it would discard termination/generation facts.
//! N7-D captures the already received chart bytes inside one writer scope. Extra
//! provider calls to reconstruct discarded evidence were rejected; transport,
//! pacing and continuation decisions remain owned by this existing client.
//! Minimal LS증권 OpenAPI REST client for historical candles (개선계획: 데이터는
//! LS로). The realtime feed already uses LS (md:*); this brings the *persistent*
//! candle store onto LS too via the **통합차트** TRs (`t8451` 일주월년 / `t8452`
//! N분), which carry an `exchgubun` field (K:KRX / N:NXT / U:통합) so both KRX and
//! NXT venues are sourced from LS — replacing the KIS chart REST. `sujung="Y"`
//! requests split/dividend-adjusted prices, so the daily store is
//! corporate-action-adjusted at the source (covers H1 수정주가/배당락).
//!
//! LS REST credentials and OAuth remain only in the central egress.  This module
//! submits allowlisted TR bodies and never chooses an upstream host/path.
//! P4b removes the two interactive full-history wrappers: only audited
//! ingestion/repair writers may walk history, while read consumers submit E1
//! store-miss requests. The one-page/current-bucket methods remain separate
//! live-leg interfaces; routing a miss through them was rejected.
//! P4d also removes the three interactive index walks (`t8409`/`t8429`/`t3518`);
//! index transports now enter only through `call_ingestion_page` and the durable
//! writer. Keeping unused public wrappers was rejected because importability is
//! itself a bypass even when today's route table has no caller.
//! V1a fixes the documented `kind=S` price scale at this single parser boundary:
//! LS declares two display decimals while its JSON example encodes 13240.77 as
//! `132.4077`, so all four t3518 OHLC fields are multiplied by 100. Applying the
//! correction downstream was rejected because it would leave other ingestion
//! consumers and integrity checks in the wrong unit.
//!
//! P1 B2 keeps o3101 `gubun=""`: the checked local LS field specification calls
//! it a required reserved input but publishes no enumerated value. Guessing `0`
//! was rejected; the scheduled proxy response now carries row/exchange/product
//! diagnostics so the value can be validated without an extra broker call.
//!
//! B2 follow-up conclusion: o3101 is a `tr_cont`-paged master. A single response
//! only contained the first (HKEX) product family, so NQ/ES were falsely reported
//! unavailable. The master walk now merges every response page through the same
//! central coordinator pacing used by the existing chart walks. Returning a
//! partial master after the safety cap was rejected because it recreates the
//! false-negative contract selection failure this walk exists to prevent.
//!
//! N7-C keeps the legacy in-method retry policy for deep/interactive walks, but
//! gives the domestic incremental updater one-attempt variants. Retrying both
//! here and in the durable coordinate state machine was rejected because the
//! recorded three-attempt budget could conceal dozens of actual LS requests.
//! U11 retains conflicting same-epoch rows and bounded page progress for its
//! evidence consumer. Legacy history dedup is unchanged; erasing conflicts or
//! completed pages on timeout would invent coverage at the display boundary.
//! N14-D threads admitted ET weekend bounds only through confirmed background
//! W/M/Y legs; D/minute and forming interactive legs retain their existing path.

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::candle::Candle;
use crate::ls_coordinator::Continuation as LsContinuation;

struct CoordinatedRequest<'a> {
    body: &'a Value,
    tr: &'a str,
    lane: &'a str,
    cursor: &'a str,
    work_unit: &'a str,
    continuation: LsContinuation<'a>,
    execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
    max_physical_attempts: Option<u8>,
}

struct OverseasChartRequest<'a> {
    tr_cd: &'a str,
    body: &'a Value,
    first_page: bool,
    lane: &'a str,
    work_unit: &'a str,
    execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
    max_physical_attempts: Option<u8>,
}

struct TrPageRequest<'a> {
    tr_cd: &'a str,
    body: Value,
    continuation_key: &'a str,
    continuation: bool,
    lane: &'a str,
    validate_provider: bool,
    execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
}

/// Read-only evidence for the existing bounded t8452 transport.
#[derive(Clone, Debug)]
pub(crate) struct MinuteWalk {
    pub rows: Vec<Candle>,
    pub pages: u32,
    pub termination: String,
    pub generation_id: String,
    pub boundary_proven: bool,
}
pub(crate) type MinuteWalkProgress = std::sync::Arc<std::sync::Mutex<Option<MinuteWalk>>>;

/// LS 차트 TR의 검증된 요청 간격. 실제 admission은 provider-wide coordinator가
/// 담당하고, 이 값은 긴 walk의 시간/호출 예산 산정에만 쓰인다.
///
/// **공개 상수인 이유**: 게이트가 완전 직렬이라 "이 walk 이 몇 초를 잡는가 = 페이지
/// 수 × 이 값"이고, 그 산술로 레그 타임아웃을 정해야 하는 호출자
/// ([`crate::us_candle_store`] 백필)가 있다. 값을 상수로 노출하지 않으면 그쪽이
/// 1.1 을 다시 손으로 적게 되고, 한쪽만 바뀌는 순간 타임아웃이 레그 비용보다
/// 작아진다 — 그 조합이 정확히 "매 런 타임아웃 + 0행 + 0진전" 사고다.
pub const LS_PACE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(1100);

/// LS o3101 `입력구분(예비)`. The official field table has no allowed-value legend.
pub const OVERSEAS_FUTURE_MASTER_GUBUN: &str = "";

/// o3101 master walk safety cap. The coordinator owns the documented 1 req/s
/// pacing (1.1s safety interval), so the worst-case slot occupancy is 35.2s.
/// A still-continuing response at this cap is an error, never a partial master.
const OVERSEAS_FUTURE_MASTER_MAX_PAGES: u32 = 32;

/// Complete o3101 master plus the number of broker response pages merged into it.
pub struct OverseasFutureMasterFetch {
    pub payload: Value,
    pub pages: u32,
}

/// Shared exponential backoff with deterministic ±10% jitter. The coordinator
/// still decides admission; this delay prevents every caller rejected in the
/// same burst from returning to the queue on one fixed linear cadence.
fn ls_retry_delay(attempt: u32) -> std::time::Duration {
    let exponent = attempt.saturating_sub(1).min(5);
    let base_ms = (250u64.saturating_mul(1u64 << exponent)).min(5_000);
    let jitter_percent = 90 + ((attempt as u64 * 17) % 21);
    std::time::Duration::from_millis(base_ms * jitter_percent / 100)
}

/// 다중 페이지 walk 을 부르는 **긴 호출자**가 넘기는 제어 손잡이.
///
/// # 왜 필요한가 — "타임아웃 = 0행 + 0진전"을 없애기 위해서다
/// 백필은 walk 전체를 하나의 future 로 돌리고 그 future 를
/// [`crate::backfill_util::timed_fetch`] 로 감싼다. 타임아웃이 나면 future 가
/// **취소**되므로 (a) 그때까지 받은 봉이 통째로 사라지고, (b) 예산에도 안 잡히고,
/// (c) 재개 커서도 안 움직인다. 그러면 다음 런이 같은 지점에서 같은 시간을 다시
/// 태운다 — 국장 크롤이 그만큼 굶는데 진전은 영원히 0 이다.
///
/// 그래서 walk 스스로가 벽시계 상한을 알게 한다. `deadline` 을 넘기면 walk 은
/// **받은 만큼을 들고 정상 반환**한다(`end_signal` 을 세우지 않으므로
/// `truncated=true` 로 나가고, 호출부는 그것을 미완으로 분류해 재개 커서를 남긴다).
///
/// `calls` 는 실제로 게이트를 지난 요청 수다. **future 가 취소되거나 Err 로 끝나도
/// 남는다**(외부 카운터라서). 예산(`RunBudget`)이 "이 런이 게이트를 몇 초 잡았나"의
/// 유일한 진실이 되려면 성공 경로의 반환값만으로는 부족하다 — throttle 재시도와
/// 0행 페이지도 coordinator permit을 쓰지만 `OverseasChartFetch::pages` 에는 안 잡힌다.
#[derive(Default, Clone)]
pub struct OverseasWalkGuard {
    /// 이 시각을 넘기면 다음 페이지를 시작하지 않는다. `None` 이면 무제한.
    pub deadline: Option<std::time::Instant>,
    /// 게이트를 지난 요청 수 누적기(재시도·0행 페이지 포함).
    pub calls: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// 이 walk가 예약할 수 있는 실제 요청 수. 성공 페이지뿐 아니라 throttle 재시도도
    /// 같은 슬롯을 쓰며, `calls`가 없는데 상한만 있으면 안전하게 첫 호출부터 막는다.
    pub max_calls: Option<u32>,
}

impl OverseasWalkGuard {
    /// 벽시계 상한을 넘겼는가 — **순수 판정이라 테스트가 고정한다.**
    pub(crate) fn expired_at(&self, now: std::time::Instant) -> bool {
        self.deadline.is_some_and(|d| now >= d)
    }

    fn expired(&self) -> bool {
        self.expired_at(std::time::Instant::now())
    }

    /// 다음 실제 요청 슬롯을 원자 예약한다. 페이지 상한은 성공 응답만 세므로 throttle
    /// 재시도를 포함한 런 예산의 hard cap이 될 수 없다. 이 메서드가 `false`면 walk는
    /// 받은 부분 결과만 반환하고 호출을 더 만들지 않는다.
    fn reserve_call(&self) -> bool {
        if self.expired() {
            return false;
        }
        match (self.calls.as_ref(), self.max_calls) {
            (Some(calls), Some(limit)) => calls
                .fetch_update(
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                    |used| (used < limit).then_some(used + 1),
                )
                .is_ok(),
            (Some(calls), None) => {
                calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                true
            }
            (None, Some(_)) => false,
            (None, None) => true,
        }
    }
}

/// [`OverseasWalkGuard`] 의 옵션 판을 다루는 소도구 — 호출부가 `None` 을 넘겨도
/// 분기를 두 벌 쓰지 않게 한다.
#[cfg(test)]
fn guard_expired(guard: Option<&OverseasWalkGuard>) -> bool {
    guard.is_some_and(|g| g.expired())
}

fn guard_reserve_call(guard: Option<&OverseasWalkGuard>) -> bool {
    guard.is_none_or(OverseasWalkGuard::reserve_call)
}

fn request_cursor(body: &Value) -> String {
    let Some(block) = body
        .as_object()
        .and_then(|root| root.values().find_map(Value::as_object))
    else {
        return String::new();
    };
    ["cts_date", "cts_time", "cts_info"]
        .into_iter()
        .filter_map(|key| {
            block
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| format!("{key}={value}"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// LS t3320 요청은 응답의 `gicode=A005930` 형식과 달리 6자리 종목코드를 받는다.
fn domestic_financial_gicode(shcode: &str) -> String {
    shcode.trim().trim_start_matches('A').to_string()
}

struct CoordinatedResponse {
    status: Option<reqwest::StatusCode>,
    headers: reqwest::header::HeaderMap,
    body: String,
    sent_at: String,
    attempts: u32,
    network_error: Option<String>,
}

impl CoordinatedResponse {
    fn status_ok(&self) -> bool {
        self.status.is_some_and(|status| status.is_success())
    }
}

#[derive(Clone)]
pub struct LsAuth {
    /// Cross-process pre-send boundary. LS credentials without a coordinator do
    /// not construct this client, so no process-local rate fallback can split the
    /// provider-wide budget.
    coordinator: crate::ls_coordinator::Client,
    /// Narrow HMAC principal used by every background ingestion/backfill call.
    /// Missing configuration fails only that lane closed; it never falls back
    /// to the broad core-engine principal.
    ingestion: Option<crate::ls_coordinator::Client>,
}

impl LsAuth {
    #[cfg(test)]
    pub(crate) fn test_fixture_at(base: &str) -> Self {
        let client = crate::ls_coordinator::Client::test_fixture(base.into());
        Self {
            coordinator: client.clone(),
            ingestion: Some(client),
        }
    }

    /// HALT-1 uses the core read principal, one physical attempt per list page.
    pub(crate) async fn halt_page(
        &self,
        body: &Value,
        key: &str,
        continuation: bool,
    ) -> Result<crate::ls_coordinator::ExecuteResponse> {
        self.coordinator
            .execute(crate::ls_coordinator::ExecuteInput {
                tr: "t1405",
                lane: "background-repair/backfill",
                cursor: "",
                work_unit: "kr-halt-list",
                body,
                continuation: LsContinuation::new(key, continuation),
                execution_window: None,
                max_physical_attempts: Some(1),
            })
            .await
    }

    pub(crate) async fn healthy_collection_keys(&self, tr: &str) -> usize {
        self.coordinator.healthy_collection_keys(tr).await
    }

    pub(crate) async fn halt_key_health(&self) -> Option<usize> {
        self.coordinator.collection_key_health("t1405").await
    }

    /// Build only from coordinator URL/caller secret. `None` means central
    /// egress unavailable; callers fail closed and never reopen KIS fallback.
    pub fn from_env(_http: reqwest::Client) -> Option<Self> {
        let coordinator = crate::ls_coordinator::Client::from_env()?;
        let ingestion = crate::ls_coordinator::Client::from_env_for(
            Some("ingestion"),
            "LS_COORDINATOR_INGESTION_AUTH_SECRET_FILE",
            "/run/secrets/ls_coordinator_ingestion",
        );
        Some(Self {
            coordinator,
            ingestion,
        })
    }

    pub(crate) async fn weekend_transport_capability(
        &self,
    ) -> crate::weekend_period_queue::WeekendTransportCapability {
        let signed_start_end_window = match self.ingestion.as_ref() {
            Some(client) => client.supports_signed_execution_window().await,
            None => false,
        };
        crate::weekend_period_queue::WeekendTransportCapability {
            signed_start_end_window,
        }
    }

    async fn send_coordinated(
        &self,
        request: CoordinatedRequest<'_>,
    ) -> Result<CoordinatedResponse> {
        let CoordinatedRequest {
            body,
            tr,
            lane,
            cursor,
            work_unit,
            continuation,
            execution_window,
            max_physical_attempts,
        } = request;
        let coordinator = if lane == "background-repair/backfill" {
            self.ingestion
                .as_ref()
                .ok_or_else(|| anyhow!("LS ingestion principal is unavailable"))?
        } else {
            &self.coordinator
        };
        let response = coordinator
            .execute(crate::ls_coordinator::ExecuteInput {
                tr,
                lane,
                cursor,
                work_unit,
                body,
                continuation,
                execution_window,
                max_physical_attempts,
            })
            .await?;
        let mut headers = reqwest::header::HeaderMap::new();
        for (key, value) in response.headers {
            if let (Ok(name), Ok(value)) = (
                reqwest::header::HeaderName::from_bytes(key.as_bytes()),
                reqwest::header::HeaderValue::from_str(&value),
            ) {
                headers.insert(name, value);
            }
        }
        crate::candle_provenance::capture_ls(
            body,
            tr,
            &response.raw_payload,
            response.status,
            &headers,
            &response.sent_at,
        );
        Ok(CoordinatedResponse {
            status: reqwest::StatusCode::from_u16(response.status).ok(),
            headers,
            body: response.raw_payload,
            sent_at: response.sent_at,
            attempts: response.attempts,
            network_error: response.error,
        })
    }

    /// Fetch adjusted (`sujung=Y`) candles for one (code, period) over a date
    /// range via the unified chart `t8451`. `period` is D/W/M/Y; `exchgubun`
    /// selects the exchange (K:KRX / N:NXT / U:통합). Follows `cts_date`
    /// continuation so long ranges page through fully.
    pub async fn fetch_daily_chart(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            40,
            12,
            "background-repair/backfill",
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_daily_chart_windowed(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        execution_window: crate::ls_coordinator::ExecutionWindow,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            40,
            12,
            "background-repair/backfill",
            Some(execution_window),
            None,
        )
        .await
    }

    /// 읽기 시점 **오늘 봉 1개**용 단일 페이지 조회 — 연속 커서(`cts_date`)를 따라가지 않는다.
    ///
    /// `fetch_daily_chart`는 설계상 전 이력 페이저다(최대 40페이지 × 500행, 페이지마다
    /// coordinator t8451 slot 1100ms). 차트 1건을 그리려고 그 워커를 재사용하면 한 번의 읽기가 LS 계정
    /// 초당1 예산을 여러 콜 태우고 게이트웨이 10초 타임아웃을 넘긴다 — 실측(2026-08-03,
    /// 000660, exchgubun=K, qrycnt=500): `sdate=edate=20260803`은 rows=500
    /// (20240711..20260803) + `cts_date='20240710'`으로 뒤로 계속 페이징한다. 하한을 벌린
    /// `sdate=20260727`은 rows=6, `cts_date=''`, 0.05s로 한 페이지에 끝난다.
    /// 그래서 이 경로는 **1페이지 고정**이고 호출부는 sdate를 항상 edate보다 앞서 잡는다.
    pub async fn fetch_daily_chart_page(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            20,
            1,
            12,
            "interactive-market-data",
            None,
            None,
        )
        .await
    }

    /// Incremental-updater variant. Provider retries are owned by N7-C's durable
    /// coordinate state machine, so this layer performs exactly one attempt per
    /// page and surfaces throttling together with `Retry-After` evidence.
    #[cfg(test)]
    pub async fn fetch_daily_chart_for_update(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            40,
            1,
            "background-repair/backfill",
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(crate) async fn fetch_daily_chart_for_update_capped(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        max_physical_attempts: u8,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            u32::from(max_physical_attempts),
            1,
            "background-repair/backfill",
            None,
            Some(max_physical_attempts),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(crate) async fn fetch_daily_chart_for_update_windowed(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        execution_window: crate::ls_coordinator::ExecutionWindow,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            40,
            1,
            "background-repair/backfill",
            Some(execution_window),
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(crate) async fn fetch_daily_chart_for_update_windowed_capped(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        execution_window: crate::ls_coordinator::ExecutionWindow,
        max_physical_attempts: u8,
    ) -> Result<Vec<Candle>> {
        self.fetch_daily_chart_bounded(
            code,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            500,
            u32::from(max_physical_attempts),
            1,
            "background-repair/backfill",
            Some(execution_window),
            Some(max_physical_attempts),
        )
        .await
    }

    /// `fetch_daily_chart`/`fetch_daily_chart_page` 공용 구현. `qrycnt`는 페이지당 행 수,
    /// `max_pages`는 연속 커서를 따라갈 최대 페이지 수(1이면 커서를 아예 따라가지 않는다).
    async fn fetch_daily_chart_bounded(
        &self,
        code: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        qrycnt: u32,
        max_pages: u32,
        max_transient_attempts: u32,
        lane: &str,
        execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
        max_physical_attempts: Option<u8>,
    ) -> Result<Vec<Candle>> {
        let work_unit = format!("{code}:{period}:{exchgubun}");
        let gubun = ls_period_gubun(period);
        let mut out: Vec<Candle> = Vec::new();
        let mut cts_date = String::new();
        let mut rate_limit_retries: u32 = 0;
        let mut pages: u32 = 0;
        let mut physical_remaining = max_physical_attempts;
        // Bounded continuation loop (each page returns up to ~500 rows). A transient
        // rate-limit (HTTP 500 + `IGW00201`/"거래건수를 초과") retries the SAME cursor
        // with backoff instead of aborting the whole multi-page fetch; a persistent
        // block or any other HTTP error returns Err so callers never mistake a
        // truncated fetch for a complete one (the backfill marks Ok results as done).
        while pages < max_pages {
            if physical_remaining == Some(0) {
                return Err(anyhow!(
                    "ls t8451 physical send budget exhausted for {code}/{period}"
                ));
            }
            // Gate EVERY request incl. the first/only page. The daily updater's
            // recent-window D/W/M/Y fetches are single-page (they break before any
            // continuation), so gating only continuations left them un-paced and
            // bursting past LS's 초당1 limit — which rate-limited the concurrent
            // minute backfill into empty pages (the shallow-store root cause).
            let body = serde_json::json!({
                "t8451InBlock": {
                    "shcode": code,
                    "gubun": gubun,
                    "qrycnt": qrycnt,
                    "sdate": start_yyyymmdd,
                    "edate": end_yyyymmdd,
                    "cts_date": cts_date,
                    "comp_yn": "N",
                    "sujung": "Y",
                    "exchgubun": exchgubun,
                }
            });
            let response = self
                .send_coordinated(CoordinatedRequest {
                    body: &body,
                    tr: "t8451",
                    lane,
                    cursor: &cts_date,
                    work_unit: &work_unit,
                    continuation: LsContinuation::new("", !cts_date.is_empty()),
                    execution_window,
                    max_physical_attempts: physical_remaining,
                })
                .await?;
            if let Some(remaining) = physical_remaining.as_mut() {
                *remaining =
                    remaining.saturating_sub(u8::try_from(response.attempts).unwrap_or(u8::MAX));
            }
            let status_ok = response.status_ok();
            let status_code = response.status.map(|status| status.as_u16()).unwrap_or(0);
            let network_err = response.network_error.is_some();
            let retry_after = response
                .headers
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok());
            let body_text = response.body;
            // Rate-limit detection is HTTP-status-independent: the measured shape is
            // HTTP 500 + IGW00201, but a 200-with-IGW00201 body must not be mistaken
            // for a genuine empty page.
            let rate_limited = network_err
                || body_text.contains("IGW00201")
                || body_text.contains("거래건수를 초과");
            if rate_limited {
                rate_limit_retries += 1;
                if rate_limit_retries >= max_transient_attempts.max(1) {
                    return Err(anyhow!(
                        "ls t8451 rate-limited persistently for {code}/{period} (page {pages}){}",
                        retry_after
                            .map(|seconds| format!(" retry_after_seconds={seconds}"))
                            .unwrap_or_default()
                    ));
                }
                tokio::time::sleep(ls_retry_delay(rate_limit_retries)).await;
                continue; // retry the SAME cursor (do not advance cts)
            }
            rate_limit_retries = 0;
            if !status_ok {
                if body_text.contains("IGW40011") {
                    break; // "조회할 자료 없음" → genuine empty for this code/exchange
                }
                return Err(anyhow!(
                    "ls t8451 error status={status_code} for {code}/{period}: {}{}",
                    body_text.chars().take(200).collect::<String>(),
                    retry_after
                        .map(|seconds| format!(" retry_after_seconds={seconds}"))
                        .unwrap_or_default()
                ));
            }
            let payload: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
            let rows = parse_t8451_candles(&payload);
            // **0행 페이지의 rsp_cd 검증** (A2/A5). HTTP 200 이어도 본문이 비정상
            // rsp_cd(또는 파싱 불가)면 "성공 + 0행"이 아니라 실패다 — 이걸 Ok(빈)
            // 으로 접으면 ① 오늘 봉 프로브가 장애를 "그 축엔 자료 없음"(axis_empty)
            // 으로 둔갑시키고 ② 백필이 부분 응답을 완주로 오인한다. 확정 빈은
            // rsp_cd 00000(실측: 200 + 00000 + 0행 = "해당자료가 없습니다") 또는
            // IGW40011 뿐이다. 행이 온 페이지는 그 자체로 유효하다.
            if rows.is_empty() {
                let rsp_cd = payload
                    .get("rsp_cd")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if !zero_row_page_is_genuine_empty(rsp_cd) {
                    return Err(anyhow!(
                        "ls t8451 zero-row page with rsp_cd '{rsp_cd}' for {code}/{period} \
                         (page {pages}) — not a genuine empty answer"
                    ));
                }
            }
            let next_cts = payload
                .get("t8451OutBlock")
                .and_then(|b| b.get("cts_date"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let page_empty = rows.is_empty();
            pages += 1;
            out.extend(rows);
            // Stop when no continuation token, it stops advancing, or page empty.
            if next_cts.is_empty() || next_cts == cts_date || page_empty {
                break;
            }
            cts_date = next_cts;
        }
        out.sort_by_key(|c| c.ts);
        out.dedup_by_key(|c| c.ts);
        Ok(out)
    }

    /// Fetch N-minute candles for one code over [`start`, `end`] via the unified
    /// chart `t8452`. `ncnt` is the minute interval (e.g. 15); `exchgubun` selects
    /// the exchange (K:KRX / N:NXT / U:통합). Pages backward with the
    /// `cts_date`/`cts_time` continuation (each page ~500 bars); LS retains roughly
    /// 1 year of minute history, so a bounded loop walks the whole available range.
    #[cfg(test)]
    pub async fn fetch_minute_chart(
        &self,
        code: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
    ) -> Result<Vec<Candle>> {
        self.fetch_minute_chart_bounded(
            code,
            ncnt,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            600,
            None,
            12,
            "background-repair/backfill",
        )
        .await
    }

    /// Incremental-updater variant; see [`Self::fetch_daily_chart_for_update`].
    #[cfg(test)]
    pub async fn fetch_minute_chart_for_update(
        &self,
        code: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
    ) -> Result<Vec<Candle>> {
        self.fetch_minute_chart_bounded(
            code,
            ncnt,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            600,
            None,
            1,
            "background-repair/backfill",
        )
        .await
    }

    /// `fetch_minute_chart`와 증거 반환 bounded reader의 공용 구현.
    /// `since_ts` 가 `Some` 이면 유계 모드다 — 그 시각 이전 봉을 만나거나
    /// `max_pages` 에 닿으면 정상 종료(Ok)이고, `None` 이면 기존 백필 규약대로
    /// 히스토리 끝에 도달하지 못한 종료는 Err 다.
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    async fn fetch_minute_chart_bounded(
        &self,
        code: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        max_pages: u32,
        since_ts: Option<i64>,
        max_transient_attempts: u32,
        lane: &str,
    ) -> Result<Vec<Candle>> {
        Ok(self
            .fetch_minute_chart_bounded_evidence(
                code,
                ncnt,
                start_yyyymmdd,
                end_yyyymmdd,
                exchgubun,
                max_pages,
                since_ts,
                max_transient_attempts,
                lane,
                None,
            )
            .await?
            .rows)
    }

    /// U11 retains actual termination and acquisition identity; no extra request.
    pub(crate) async fn fetch_minute_chart_since_evidence(
        &self,
        code: &str,
        exchgubun: &str,
        since_ts: i64,
        progress: MinuteWalkProgress,
    ) -> Result<MinuteWalk> {
        self.fetch_minute_chart_bounded_evidence(
            code,
            1,
            "",
            "",
            exchgubun,
            3,
            Some(since_ts),
            12,
            "interactive-market-data",
            Some(progress),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_minute_chart_bounded_evidence(
        &self,
        code: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        exchgubun: &str,
        max_pages: u32,
        since_ts: Option<i64>,
        max_transient_attempts: u32,
        lane: &str,
        progress: Option<MinuteWalkProgress>,
    ) -> Result<MinuteWalk> {
        let work_unit = format!("{code}:{ncnt}m:{exchgubun}");
        minute_chart_walk_with_progress(
            code,
            ncnt,
            start_yyyymmdd,
            end_yyyymmdd,
            exchgubun,
            max_pages,
            since_ts,
            max_transient_attempts,
            progress,
            |body, cursor, continuation| {
                let work_unit = work_unit.clone();
                async move {
                    self.send_coordinated(CoordinatedRequest {
                        body: &body,
                        tr: "t8452",
                        lane,
                        cursor: &cursor,
                        work_unit: &work_unit,
                        continuation: LsContinuation::new("", continuation),
                        execution_window: None,
                        max_physical_attempts: None,
                    })
                    .await
                }
            },
        )
        .await
    }

    /// 선택 종목 공매도 일별 추이(t1927). 시장 전체 ranking은 만들지 않는다.
    pub async fn fetch_short_sale_daily(
        &self,
        shcode: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
    ) -> Result<Value> {
        self.call_tr(
            "/stock/etc",
            "t1927",
            serde_json::json!({
                "t1927InBlock": {
                    "shcode": shcode,
                    "date": "",
                    "sdate": start_yyyymmdd,
                    "edate": end_yyyymmdd,
                }
            }),
        )
        .await
    }

    /// 선택 종목 대차거래 일간 추이(t1941).
    pub async fn fetch_loan_daily(
        &self,
        shcode: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
    ) -> Result<Value> {
        self.call_tr(
            "/stock/etc",
            "t1941",
            serde_json::json!({
                "t1941InBlock": {
                    "shcode": shcode,
                    "sdate": start_yyyymmdd,
                    "edate": end_yyyymmdd,
                }
            }),
        )
        .await
    }

    /// KOSPI200 지수선물 master(t9943). 호출자는 추측한 종목코드를 만들지 않고
    /// 이 목록에서 실제 등록 종목을 고른다.
    pub async fn fetch_index_future_master(&self) -> Result<Value> {
        self.call_tr(
            "/futureoption/market-data",
            "t9943",
            serde_json::json!({ "t9943InBlock": { "gubun": "" } }),
        )
        .await
    }

    /// 선물/옵션 현재가·종목정보(t2111).
    pub async fn fetch_domestic_future_quote(&self, focode: &str) -> Result<Value> {
        self.call_tr(
            "/futureoption/market-data",
            "t2111",
            serde_json::json!({ "t2111InBlock": { "focode": focode } }),
        )
        .await
    }

    /// 선물/옵션 5단계 현재가호가(t2112).
    pub async fn fetch_domestic_future_orderbook(&self, shcode: &str) -> Result<Value> {
        self.call_tr(
            "/futureoption/market-data",
            "t2112",
            serde_json::json!({ "t2112InBlock": { "shcode": shcode } }),
        )
        .await
    }

    /// 선물/옵션 미결제약정 일별 추이(t2424).
    pub async fn fetch_domestic_future_open_interest(&self, focode: &str) -> Result<Value> {
        self.call_tr(
            "/futureoption/market-data",
            "t2424",
            serde_json::json!({
                "t2424InBlock": {
                    "focode": focode,
                    "bdgubun": "2",
                    "nmin": 0,
                    "tcgubun": "0",
                    "cnt": 30,
                }
            }),
        )
        .await
    }

    /// 해외선물 master(o3101). NQ/ES front contract 선택의 유일한 입력이다.
    /// 응답 헤더 `tr_cont=Y` 동안 같은 body를 continuation으로 다시 보내고 모든
    /// `o3101OutBlock`을 병합한다. 요청별 1/s pace는 중앙 coordinator가 소유한다.
    pub async fn fetch_overseas_future_master(&self) -> Result<OverseasFutureMasterFetch> {
        let body = serde_json::json!({
            "o3101InBlock": { "gubun": OVERSEAS_FUTURE_MASTER_GUBUN }
        });
        let mut acc = OverseasFutureMasterAccumulator::default();
        loop {
            let continuation_key = acc.continuation_key.clone();
            let page = self
                .call_tr_page(
                    "/overseas-futureoption/market-data",
                    "o3101",
                    body.clone(),
                    &continuation_key,
                    acc.pages > 0,
                )
                .await?;
            if !acc.absorb(page)? {
                return Ok(acc.finish());
            }
        }
    }

    /// 해외선물 현재가·종목정보(o3105).
    pub async fn fetch_overseas_future_quote(&self, symbol: &str) -> Result<Value> {
        self.call_tr(
            "/overseas-futureoption/market-data",
            "o3105",
            serde_json::json!({ "o3105InBlock": { "symbol": symbol } }),
        )
        .await
    }

    /// 해외선물 5단계 현재가호가(o3106).
    pub async fn fetch_overseas_future_orderbook(&self, symbol: &str) -> Result<Value> {
        self.call_tr(
            "/overseas-futureoption/market-data",
            "o3106",
            serde_json::json!({ "o3106InBlock": { "symbol": symbol } }),
        )
        .await
    }

    // -----------------------------------------------------------------------
    // 해외주식(미장) 차트 — g3203 N분 / g3204 일주월년, `/overseas-stock/chart`
    //
    // 국장 t8451/t8452 와 **다른 함수**여야 하는 이유:
    //  1) 필드명이 다르다. `time`→`loctime`, `jdiff_vol`→`exevol`(분봉) / `volume`
    //     (일봉). `parse_ls_minute_candles` 를 재사용하면 전 행이 조용히 0 이 된다.
    //  2) 시각 기준이 다르다. LS 해외는 **현지(ET) 벽시계**를 준다.
    //     `parse_yyyymmdd_hhmmss` 는 `kst_naive_to_epoch` 전제라 그대로 쓰면
    //     13/14시간 어긋나고 오차가 DST 로 바뀐다 — 프론트 `toKstTimestamp` 버그의
    //     서버 재현이다. 변환은 `us_session::local_yyyymmdd_hhmmss_to_epoch` 하나로만.
    //  3) 축이 다르다. 국장은 `exchgubun`(K/N/U), 해외는 `exchcd`(81 뉴욕·아멕스 /
    //     82 나스닥) + `keysymbol`(예 `82TSLA`). 근거: DOC:7545-7595(g3101),
    //     ls-market-feed/universe.go:246-256 의 실사용 매핑.
    //
    // 근거 문서: docs/broker-apis/ls-sec-openapi-tr-field-spec-ko.md
    //   g3203 DOC:22233-22302 / g3204 DOC:22304-22371
    // -----------------------------------------------------------------------

    /// 해외주식 N분봉(`g3203`). `exchcd` 는 "81"/"82", `symbol` 은 티커, `ncnt` 는 분
    /// 간격이다. `[start_yyyymmdd, end_yyyymmdd]` 는 **현지(ET) 날짜**로 보낸다.
    ///
    /// `stop_before_local_date` 가 있으면 그 날짜보다 이른 행이 페이지에 나타나는
    /// 즉시 커서를 그만 따라간다(t8452 의 `since_ts` 유계 모드와 같은 규약) — 하루치
    /// 차트를 그리려고 1년 히스토리를 페이징하지 않기 위한 장치다. LS 는 계정 단위
    /// 초당 1콜(coordinator slot)이라 페이지 하나가 1.1초를 통째로 먹는다(CLAUDE.md 7).
    ///
    /// **절단은 Err 가 아니다.** 이 경로는 백필이 아니라 차트 읽기이므로 "있는 만큼"이
    /// 정답이고, 페이지 상한에 걸리면 [`OverseasChartFetch::truncated`] 로 알린다.
    /// 반대로 지속적 throttle·HTTP 오류는 반드시 `Err` 다 — 조용한 빈 배열이
    /// "이 종목엔 봉이 없다"로 읽히면 화면이 말없이 다른 세션으로 폴백한다.
    #[allow(clippy::too_many_arguments)]
    pub async fn fetch_overseas_minute_chart(
        &self,
        exchcd: &str,
        symbol: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        stop_before_local_date: Option<&str>,
        guard: Option<&OverseasWalkGuard>,
    ) -> Result<OverseasChartFetch> {
        self.walk_overseas_minute(
            exchcd,
            symbol,
            ncnt,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages,
            stop_before_local_date,
            None,
            guard,
        )
        .await
    }

    /// UC-4 주기 점검 꼬리 조회(1분). 페이지는 최신부터 거슬러 가므로, **구간 시작이
    /// `since_ts`(직전 검증 prefix 의 API 권위 경계)보다 이른 행**이 페이지에 나타나면
    /// 그 사이가 전부 관측된 것이다 → `reached_floor=true` 로 멈춘다. 행 수로 범위를
    /// 추정하지 않는다(500행 ≠ 500분 — 무체결 분에는 행이 없다). 연속조회가 남았는데
    /// 아직 경계에 못 닿았으면 `max_pages` 까지 이어 받고, 그래도 못 닿으면 절단
    /// (`truncated`)으로 남아 호출부가 경계를 전진시키지 않는다.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_overseas_minute_tail(
        &self,
        exchcd: &str,
        symbol: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        since_ts: i64,
        max_pages: u32,
    ) -> Result<OverseasChartFetch> {
        self.walk_overseas_minute(
            exchcd,
            symbol,
            1,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages,
            None,
            Some(since_ts),
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn walk_overseas_minute(
        &self,
        exchcd: &str,
        symbol: &str,
        ncnt: u32,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        stop_before_local_date: Option<&str>,
        stop_before_start_ts: Option<i64>,
        guard: Option<&OverseasWalkGuard>,
    ) -> Result<OverseasChartFetch> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let exchcd = exchcd.trim().to_string();
        let lane = if guard.is_some() {
            "background-repair/backfill"
        } else {
            "interactive-market-data"
        };
        let work_unit = format!("{exchcd}{symbol}:{ncnt}m");
        let mut acc = OverseasChartFetch::new("g3203");
        acc.request_generation = crate::us_chart_observation::next_generation();
        acc.first_page_requested_at = Some(chrono::Utc::now().timestamp());
        acc.requested_start_date = start_yyyymmdd.to_string();
        let mut cts_date = String::new();
        let mut cts_time = String::new();
        let mut throttle_retries: u32 = 0;
        let mut pages: u32 = 0;
        // 종료는 **LS 응답**(`continuation_after_page`) 또는 **요청 하한**이 결정한다.
        // `max_pages` 는 폭주 방지 최후 방어선일 뿐이다.
        while pages < max_pages {
            // 벽시계 상한([`OverseasWalkGuard`]). **받은 봉을 버리지 않는다** —
            // `end_signal` 을 세우지 않고 빠져나가므로 `truncated=true` 가 되고,
            // 호출부가 미완으로 분류해 재개 커서를 남긴다. 바깥
            // `timed_fetch` 가 future 를 취소해 버리는 것과 정반대의 결과다.
            if !guard_reserve_call(guard) {
                break;
            }
            let body = serde_json::json!({
                "g3203InBlock": {
                    // 지연구분 "R" — 기존 해외 TR 사용처와 동일(handlers/symbols.go:355 g3190,
                    // :353 g3104). DOC:7552 의 g3101 요청 예시 값도 R 이다.
                    "delaygb": "R",
                    "keysymbol": format!("{exchcd}{symbol}"),
                    "exchcd": exchcd,
                    "symbol": symbol,
                    "ncnt": ncnt,
                    // 비압축 상한 500행/페이지. OpenAPI 는 압축을 제공하지 않으므로
                    // comp_yn 은 "N" 고정이다(DOC:6600 국내 동형 TR 의 온전한 렌더).
                    "qrycnt": OVERSEAS_CHART_PAGE_ROWS,
                    "comp_yn": "N",
                    "sdate": start_yyyymmdd,
                    "edate": end_yyyymmdd,
                    "cts_date": cts_date,
                    "cts_time": cts_time,
                }
            });
            let outcome = self
                .post_overseas_chart(OverseasChartRequest {
                    tr_cd: "g3203",
                    body: &body,
                    first_page: cts_date.is_empty() && cts_time.is_empty(),
                    lane,
                    work_unit: &work_unit,
                    execution_window: None,
                    max_physical_attempts: None,
                })
                .await?;
            let page = match outcome {
                OverseasPageOutcome::NoData(_) => {
                    acc.genuine_empty = acc.candles.is_empty();
                    acc.end_signal = Some(EndSignal::NoData);
                    break;
                }
                OverseasPageOutcome::Throttled { message: msg, .. } => {
                    throttle_retries += 1;
                    if throttle_retries >= OVERSEAS_CHART_MAX_THROTTLE_RETRIES {
                        // 끝이 아니라 일시 장애 — 타입으로 실어 보낸다
                        // ([`OverseasThrottleExhausted`] 문서: HTTP 500 은 재현되지
                        // 않았고 자료 없음은 200+0행으로 온다).
                        return Err(anyhow::Error::new(OverseasThrottleExhausted {
                            tr: "g3203".to_string(),
                            target: format!("{exchcd}{symbol}/{ncnt}m"),
                            pages,
                            retries: throttle_retries,
                            last_body: msg,
                        }));
                    }
                    {
                        let _timer = crate::us_candle_store::update_metrics::walk_throttle_wait();
                        tokio::time::sleep(ls_retry_delay(throttle_retries)).await;
                    }
                    continue; // 같은 커서를 다시 (커서를 절대 전진시키지 않는다)
                }
                OverseasPageOutcome::Page(p) => p,
            };
            throttle_retries = 0;
            acc.absorb_header(&page.payload, "g3203OutBlock");
            let rows = parse_g3203_candles(&page.payload);
            acc.parse_errors += g3203_parse_errors(&page.payload, &rows);
            let row_len = rows.len();
            let ob = page.payload.get("g3203OutBlock");
            let next_date = block_text(ob, "cts_date");
            let next_time = block_text(ob, "cts_time");
            let verdict = continuation_after_page(
                &page.tr_cont,
                row_len,
                (&next_date, &next_time),
                (&cts_date, &cts_time),
            )
            .with_context(|| {
                format!(
                    "ls g3203 {exchcd}{symbol}/{ncnt}m invalid continuation cursor after page {}",
                    pages + 1
                )
            })?;
            // 유계 모드: 하한 이전 날짜가 섞여 나오면 요청 구간을 다 받은 것이다.
            if let Some(floor) = stop_before_local_date {
                if rows.iter().any(|c| c.local_date.as_str() < floor) {
                    acc.reached_floor = true;
                }
            }
            // UC-4 꼬리: 원문 `ts` 는 구간 끝 라벨이다(보정은 `finish_minute`). 시작 =
            // 끝 − ncnt분이 경계보다 이르면 경계까지 이어졌다.
            if let Some(since) = stop_before_start_ts {
                let span = i64::from(ncnt.max(1)) * 60;
                if rows.iter().any(|c| c.ts - span < since) {
                    acc.reached_floor = true;
                }
            }
            if row_len > 0 {
                pages += 1;
                acc.candles.extend(rows);
            }
            if let Some(sig) = verdict {
                if sig == EndSignal::NoData {
                    acc.genuine_empty = acc.candles.is_empty();
                }
                acc.end_signal = Some(sig);
                break;
            }
            if acc.reached_floor {
                break;
            }
            cts_date = next_date;
            cts_time = next_time;
        }
        acc.pages = pages;
        // 절단 = LS 도 끝을 말하지 않았고 우리 하한에도 못 닿았다. 페이지 수를 세지
        // 않는다 — 상한과 실제 행수가 우연히 같아도 응답이 끝을 알렸으면 완료다.
        acc.truncated = acc.end_signal.is_none() && !acc.reached_floor;
        // **이 함수의 출력은 구간 시작 라벨이다.** 원문 끝 라벨은 파서까지고, 경계
        // 보정은 여기 한 곳에서만 일어난다(`finish_minute` 문서 참조) — 그래야 차트
        // 라우트든 캔들 스토어 라이터든 같은 규약의 봉을 받는다.
        let mut duplicate_values = std::collections::BTreeMap::new();
        for row in &acc.candles {
            let value = [row.open, row.high, row.low, row.close, row.volume];
            if duplicate_values
                .insert(row.ts, value)
                .is_some_and(|prior| prior != value)
            {
                acc.parse_errors += 1;
            }
        }
        acc.completed_at = Some(chrono::Utc::now().timestamp());
        acc.finish_minute(ncnt);
        Ok(acc)
    }

    /// 해외주식 일·주·월·년봉(`g3204`). `sujung="Y"` 로 수정주가를 요청한다(국장
    /// t8451 과 같은 규약 — 액면분할·배당락이 소스에서 반영된 값).
    ///
    /// **`gubun` 매핑은 부분 미검증이다.** 문서가 명시한 값은 `5:년` 하나뿐이고
    /// (DOC:22315 "주기구분(5:년)"), 나머지는 국내 동형 TR `t8451`(2:일 3:주 4:월
    /// 5:년, `ls_period_gubun` 에서 실사용 검증됨)과 같은 코드표라는 **추정**이다.
    /// 추정을 코드에 숨기지 않으려고 응답에 `gubun` 을 그대로 실어 보낸다 —
    /// 프로브 1콜이면 확정된다(CLAUDE.md 19: 브로커 코드 추측 금지).
    #[allow(clippy::too_many_arguments)]
    pub async fn fetch_overseas_daily_chart(
        &self,
        exchcd: &str,
        symbol: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        guard: Option<&OverseasWalkGuard>,
    ) -> Result<OverseasChartFetch> {
        self.fetch_overseas_daily_chart_inner(
            exchcd,
            symbol,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages,
            guard,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_overseas_daily_chart_windowed(
        &self,
        exchcd: &str,
        symbol: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        guard: Option<&OverseasWalkGuard>,
        execution_window: crate::ls_coordinator::ExecutionWindow,
    ) -> Result<OverseasChartFetch> {
        self.fetch_overseas_daily_chart_inner(
            exchcd,
            symbol,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages,
            guard,
            Some(execution_window),
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_overseas_daily_chart_windowed_capped(
        &self,
        exchcd: &str,
        symbol: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        guard: Option<&OverseasWalkGuard>,
        execution_window: crate::ls_coordinator::ExecutionWindow,
        max_physical_attempts: u8,
    ) -> Result<OverseasChartFetch> {
        self.fetch_overseas_daily_chart_inner(
            exchcd,
            symbol,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages.min(u32::from(max_physical_attempts)),
            guard,
            Some(execution_window),
            Some(max_physical_attempts),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn fetch_overseas_daily_chart_capped(
        &self,
        exchcd: &str,
        symbol: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        guard: Option<&OverseasWalkGuard>,
        max_physical_attempts: u8,
    ) -> Result<OverseasChartFetch> {
        self.fetch_overseas_daily_chart_inner(
            exchcd,
            symbol,
            period,
            start_yyyymmdd,
            end_yyyymmdd,
            max_pages.min(u32::from(max_physical_attempts)),
            guard,
            None,
            Some(max_physical_attempts),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_overseas_daily_chart_inner(
        &self,
        exchcd: &str,
        symbol: &str,
        period: &str,
        start_yyyymmdd: &str,
        end_yyyymmdd: &str,
        max_pages: u32,
        guard: Option<&OverseasWalkGuard>,
        execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
        max_physical_attempts: Option<u8>,
    ) -> Result<OverseasChartFetch> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let exchcd = exchcd.trim().to_string();
        let gubun = ls_period_gubun(period);
        let lane = if guard.is_some() {
            "background-repair/backfill"
        } else {
            "interactive-market-data"
        };
        let work_unit = format!("{exchcd}{symbol}:{period}");
        let mut acc = OverseasChartFetch::new("g3204");
        acc.gubun = gubun.to_string();
        let mut cts_date = String::new();
        let mut cts_info = String::new();
        let mut throttle_retries: u32 = 0;
        let mut pages: u32 = 0;
        let mut physical_remaining = max_physical_attempts;
        // 종료는 **LS 응답이 결정한다**(`continuation_after_page`). `max_pages` 는
        // 폭주 방지 최후 방어선일 뿐이고, 그 값이 걸려서 멈추면 완료가 아니라 미완이다.
        while pages < max_pages {
            if physical_remaining == Some(0) {
                return Err(anyhow::Error::new(OverseasThrottleExhausted {
                    tr: "g3204".to_string(),
                    target: format!("{exchcd}{symbol}/{period}"),
                    pages,
                    retries: throttle_retries,
                    last_body: "physical send budget exhausted".to_string(),
                }));
            }
            // 벽시계 상한 — 분봉 walk 과 같은 규약(부분 결과를 살려서 반환한다).
            if !guard_reserve_call(guard) {
                break;
            }
            let body = serde_json::json!({
                "g3204InBlock": {
                    "sujung": "Y",
                    "delaygb": "R",
                    "keysymbol": format!("{exchcd}{symbol}"),
                    "exchcd": exchcd,
                    "symbol": symbol,
                    "gubun": gubun,
                    "qrycnt": OVERSEAS_CHART_PAGE_ROWS,
                    "comp_yn": "N",
                    "sdate": start_yyyymmdd,
                    "edate": end_yyyymmdd,
                    "cts_date": cts_date,
                    "cts_info": cts_info,
                }
            });
            let outcome = self
                .post_overseas_chart(OverseasChartRequest {
                    tr_cd: "g3204",
                    body: &body,
                    first_page: cts_date.is_empty() && cts_info.is_empty(),
                    lane,
                    work_unit: &work_unit,
                    execution_window,
                    max_physical_attempts: physical_remaining,
                })
                .await?;
            let page = match outcome {
                OverseasPageOutcome::NoData(attempts) => {
                    if let Some(remaining) = physical_remaining.as_mut() {
                        *remaining =
                            remaining.saturating_sub(u8::try_from(attempts).unwrap_or(u8::MAX));
                    }
                    acc.genuine_empty = acc.candles.is_empty();
                    acc.end_signal = Some(EndSignal::NoData);
                    break;
                }
                OverseasPageOutcome::Throttled {
                    message: msg,
                    attempts,
                } => {
                    if let Some(remaining) = physical_remaining.as_mut() {
                        *remaining =
                            remaining.saturating_sub(u8::try_from(attempts).unwrap_or(u8::MAX));
                    }
                    throttle_retries += 1;
                    if max_physical_attempts.is_some()
                        || throttle_retries >= OVERSEAS_CHART_MAX_THROTTLE_RETRIES
                    {
                        // **끝이 아니라 일시 장애다.** 타입을 실어 보내야 호출부가
                        // "완료 아님 + 다음 런 재개"로 분류할 수 있다.
                        return Err(anyhow::Error::new(OverseasThrottleExhausted {
                            tr: "g3204".to_string(),
                            target: format!("{exchcd}{symbol}/{period}"),
                            pages,
                            retries: throttle_retries,
                            last_body: msg,
                        }));
                    }
                    {
                        let _timer = crate::us_candle_store::update_metrics::walk_throttle_wait();
                        tokio::time::sleep(ls_retry_delay(throttle_retries)).await;
                    }
                    continue;
                }
                OverseasPageOutcome::Page(p) => {
                    if let Some(remaining) = physical_remaining.as_mut() {
                        *remaining =
                            remaining.saturating_sub(u8::try_from(p.attempts).unwrap_or(u8::MAX));
                    }
                    p
                }
            };
            throttle_retries = 0;
            acc.absorb_header(&page.payload, "g3204OutBlock");
            let rows = parse_g3204_candles(&page.payload);
            let row_len = rows.len();
            let ob = page.payload.get("g3204OutBlock");
            let next_date = block_text(ob, "cts_date");
            let next_info = block_text(ob, "cts_info");
            let verdict = continuation_after_page(
                &page.tr_cont,
                row_len,
                (&next_date, &next_info),
                (&cts_date, &cts_info),
            )
            .with_context(|| {
                format!(
                    "ls g3204 {exchcd}{symbol}/{period} invalid continuation cursor after page {}",
                    pages + 1
                )
            })?;
            if row_len > 0 {
                pages += 1;
                acc.candles.extend(rows);
            }
            if let Some(sig) = verdict {
                if sig == EndSignal::NoData {
                    acc.genuine_empty = acc.candles.is_empty();
                }
                acc.end_signal = Some(sig);
                break;
            }
            cts_date = next_date;
            cts_info = next_info;
        }
        acc.pages = pages;
        // 절단 = "LS 가 끝났다고 말하지 않았다". 페이지 수를 세지 않는다 — 상한과
        // 실제 행수가 우연히 같아도 응답이 끝을 알렸으면 완료다.
        acc.truncated = acc.end_signal.is_none();
        acc.finish();
        Ok(acc)
    }

    /// 해외 차트 TR 한 페이지 POST. 국장 t8451/t8452 walk 과 **같은 오류 분류**를
    /// 쓴다: `IGW40011`(자료 없음)은 정상 종료, 그 밖의 non-2xx/네트워크 오류/
    /// `IGW00201`은 같은 커서 재시도 대상, 토큰 거부는 즉시 Err(여기서는 재발급을
    /// 하지 않는다 — 호출자가 페이지 루프를 다시 돌면 새 토큰을 받는다).
    ///
    /// **응답 헤더 `tr_cont` 를 본문과 함께 꺼낸다** — 본문을 소비하기 전에 읽어야
    /// 한다(`resp.text()` 가 `resp` 를 가져간다). 종전 구현이 헤더를 버려서 명세가
    /// 정의한 유일한 공식 종료 신호를 못 봤다([`OverseasPage`] 문서).
    async fn post_overseas_chart(
        &self,
        request: OverseasChartRequest<'_>,
    ) -> Result<OverseasPageOutcome> {
        let OverseasChartRequest {
            tr_cd,
            body,
            first_page,
            lane,
            work_unit,
            execution_window,
            max_physical_attempts,
        } = request;
        // UC-2: admission precedes EVERY send, including same-cursor retries.
        let validation_cap = crate::us_chart_lane::physical_attempt(tr_cd).await?;
        let max_physical_attempts = validation_cap.or(max_physical_attempts);
        let cursor = request_cursor(body);
        let response = self
            .send_coordinated(CoordinatedRequest {
                body,
                tr: tr_cd,
                lane,
                cursor: &cursor,
                work_unit,
                continuation: LsContinuation::new("", !first_page),
                execution_window,
                max_physical_attempts,
            })
            .await?;
        let status_ok = response.status_ok();
        let http_status = response
            .status
            .map(|status| status.as_u16())
            .unwrap_or_default();
        let response_at = response.sent_at.clone();
        let attempts = response.attempts;
        let network_err = response.network_error.is_some();
        let tr_cont = tr_cont_header(&response.headers);
        let tr_cont_key = tr_cont_key_header(&response.headers);
        let body_text = if let Some(error) = response.network_error {
            error
        } else {
            response.body
        };
        if body_text.contains("IGW40011") {
            return Ok(OverseasPageOutcome::NoData(attempts));
        }
        if ls_token_invalid(&body_text) {
            return Err(anyhow!(
                "ls {tr_cd} token rejected by central egress: {}",
                body_text.chars().take(160).collect::<String>()
            ));
        }
        if network_err
            || !status_ok
            || body_text.contains("IGW00201")
            || body_text.contains("거래건수를 초과")
        {
            return Ok(OverseasPageOutcome::Throttled {
                message: body_text.chars().take(120).collect::<String>(),
                attempts,
            });
        }
        let payload: Value =
            serde_json::from_str(&body_text).with_context(|| format!("ls {tr_cd} json"))?;
        let rsp_cd = payload.get("rsp_cd").and_then(Value::as_str).unwrap_or("");
        if !matches!(rsp_cd.trim(), "00000" | "00001" | "00136") {
            return Err(anyhow!(
                "ls {tr_cd} rsp_cd={rsp_cd}: {}",
                payload.get("rsp_msg").and_then(Value::as_str).unwrap_or("")
            ));
        }
        for block in [format!("{tr_cd}OutBlock"), format!("{tr_cd}OutBlock1")] {
            if payload.get(&block).is_none() {
                return Err(anyhow!("ls {tr_cd} response missing expected {block}"));
            }
        }
        Ok(OverseasPageOutcome::Page(OverseasPage {
            payload,
            tr_cont,
            tr_cont_key,
            http_status,
            response_at,
            attempts,
            raw_response: body_text,
        }))
    }

    /// POST one LS TR body through the provider-wide coordinator
    /// budget with the candle backfill) with the same throttle discipline as the
    /// chart fetchers: any non-2xx / network error / IGW00201 body retries the
    /// SAME request with backoff (LS surfaces throttle bursts as bare 500s too);
    /// a persistent block is Err. `IGW40011`(조회할 자료 없음) resolves to
    /// `Value::Null` so parsers yield an empty result instead of an error.
    /// Single-shot — no tr_cont continuation; callers bound their own
    /// ranges/counts (스펙: 각 TR의 fromdt/todt·cnt·cts는 요청 측에서 제한).
    /// 연속조회가 필요한 TR(t1602 등)은 `call_tr_paged`로 페이지별 tr_cont를
    /// 명시한다.
    async fn call_tr(&self, _path: &str, tr_cd: &str, body: Value) -> Result<Value> {
        self.call_tr_paged("", tr_cd, body, false).await
    }

    /// `call_tr`의 연속조회 변형 — `continuation=true`면 tr_cont 헤더를 Y로
    /// 보낸다(스펙: 연속 조회시 이전 OutBlock의 cts 값 + tr_cont Y). 나머지
    /// 재시도/IGW 처리 규약은 call_tr와 동일.
    async fn call_tr_paged(
        &self,
        _path: &str,
        tr_cd: &str,
        body: Value,
        continuation: bool,
    ) -> Result<Value> {
        Ok(self
            .call_tr_page(_path, tr_cd, body, "", continuation)
            .await?
            .payload)
    }

    /// `call_tr_paged`의 본문+응답 `tr_cont` 보존형. cursor가 본문에 없는
    /// o3101도 서버의 연속조회 세션을 이어갈 수 있게 헤더를 잃지 않는다.
    async fn call_tr_page(
        &self,
        _path: &str,
        tr_cd: &str,
        body: Value,
        continuation_key: &str,
        continuation: bool,
    ) -> Result<OverseasPage> {
        self.call_tr_page_lane(TrPageRequest {
            tr_cd,
            body,
            continuation_key,
            continuation,
            lane: "live-refresh",
            validate_provider: true,
            execution_window: None,
        })
        .await
    }

    /// Track E's only generic LS transport. The caller supplies an already
    /// checked TR/body, while this method hard-codes the narrow ingestion
    /// principal lane and preserves continuation headers for the durable queue.
    pub(crate) async fn call_ingestion_page(
        &self,
        tr_cd: &str,
        body: Value,
        continuation_key: &str,
        continuation: bool,
    ) -> Result<IngestionPage> {
        self.call_ingestion_page_inner(tr_cd, body, continuation_key, continuation, None)
            .await
    }

    pub(crate) async fn call_ingestion_page_windowed(
        &self,
        tr_cd: &str,
        body: Value,
        continuation_key: &str,
        continuation: bool,
        execution_window: crate::ls_coordinator::ExecutionWindow,
    ) -> Result<IngestionPage> {
        self.call_ingestion_page_inner(
            tr_cd,
            body,
            continuation_key,
            continuation,
            Some(execution_window),
        )
        .await
    }

    async fn call_ingestion_page_inner(
        &self,
        tr_cd: &str,
        body: Value,
        continuation_key: &str,
        continuation: bool,
        execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
    ) -> Result<IngestionPage> {
        let page = self
            .call_tr_page_lane(TrPageRequest {
                tr_cd,
                body,
                continuation_key,
                continuation,
                lane: "background-repair/backfill",
                validate_provider: false,
                execution_window,
            })
            .await?;
        Ok(IngestionPage {
            payload: page.payload,
            tr_cont: page.tr_cont,
            tr_cont_key: page.tr_cont_key,
            http_status: page.http_status,
            response_at: page.response_at,
            retries: page.attempts.saturating_sub(1),
            raw_response: page.raw_response,
        })
    }

    async fn call_tr_page_lane(&self, request: TrPageRequest<'_>) -> Result<OverseasPage> {
        let TrPageRequest {
            tr_cd,
            body,
            continuation_key,
            continuation,
            lane,
            validate_provider,
            execution_window,
        } = request;
        let cursor = request_cursor(&body);
        let response = self
            .send_coordinated(CoordinatedRequest {
                body: &body,
                tr: tr_cd,
                lane,
                cursor: &cursor,
                work_unit: tr_cd,
                continuation: LsContinuation::new(continuation_key, continuation),
                execution_window,
                max_physical_attempts: None,
            })
            .await?;
        let status_ok = response.status_ok();
        let http_status = response
            .status
            .map(|status| status.as_u16())
            .unwrap_or_default();
        let network_err = response.network_error.is_some();
        let tr_cont = tr_cont_header(&response.headers);
        let tr_cont_key = tr_cont_key_header(&response.headers);
        let body_text = response.body;
        let response_at = response.sent_at;
        let attempts = response.attempts;
        // Genuine "no data for this query" — never retried, empty result.
        if body_text.contains("IGW40011") {
            return Ok(OverseasPage {
                payload: Value::Null,
                tr_cont,
                tr_cont_key,
                http_status,
                response_at,
                attempts,
                raw_response: body_text,
            });
        }
        // OAuth 캐시와 재발급은 중앙 egress만 소유한다. 호출자는 토큰 거부를
        // 재전송으로 감추지 않고 명시 오류로 올린다.
        if ls_token_invalid(&body_text) {
            return Err(anyhow!(
                "ls {tr_cd} token rejected by central egress: {}",
                body_text.chars().take(160).collect::<String>()
            ));
        }
        let throttled = network_err
            || !status_ok
            || body_text.contains("IGW00201")
            || body_text.contains("거래건수를 초과");
        if throttled {
            return Err(anyhow!(
                "ls {tr_cd} throttled/errored after central retry policy: {}",
                body_text.chars().take(160).collect::<String>()
            ));
        }
        let payload: Value =
            serde_json::from_str(&body_text).with_context(|| format!("ls {tr_cd} json"))?;
        if validate_provider {
            // Provider code and expected schema are independent of transport
            // success. An OutBlock must never mask a non-success rsp_cd. The
            // ingestion caller defers this check by one layer so it can persist
            // a typed ProviderProof containing the exact raw response.
            let rsp_cd = payload.get("rsp_cd").and_then(|v| v.as_str()).unwrap_or("");
            let expected_out_block = format!("{tr_cd}OutBlock");
            if !matches!(rsp_cd.trim(), "00000" | "00001" | "00136") {
                return Err(anyhow!(
                    "ls {tr_cd} rsp_cd={rsp_cd}: {}",
                    payload
                        .get("rsp_msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                ));
            }
            if payload.get(&expected_out_block).is_none() {
                return Err(anyhow!(
                    "ls {tr_cd} response missing expected {expected_out_block}"
                ));
            }
        }
        Ok(OverseasPage {
            payload,
            tr_cont,
            tr_cont_key,
            http_status,
            response_at,
            attempts,
            raw_response: body_text,
        })
    }

    /// t1102 주식현재가 상세. 실시간 가격 seed가 아니라 52주 고저·상장주식수 등
    /// 저빈도 hero 보강 필드용이며 Gateway 장기 cache 뒤에서만 호출한다.
    pub async fn fetch_domestic_quote_detail(
        &self,
        shcode: &str,
        exchgubun: &str,
    ) -> Result<Value> {
        self.call_tr(
            "/stock/market-data",
            "t1102",
            serde_json::json!({
                "t1102InBlock": {
                    "shcode": shcode.trim(),
                    "exchgubun": exchgubun.trim(),
                }
            }),
        )
        .await
    }

    /// t3320 FNG 요약. 입력 `gicode`는 공식 명세 요청 예제 그대로 6자리다.
    ///
    /// 2026-09-01 실측에서 `A005930`은 HTTP/rsp_cd 성공이면서 모든 회사·비율
    /// 필드가 빈 문자열/0인 성공-empty 블록을 반환했다. 응답 `gicode`의 `A` 접두사를
    /// 입력에도 복제하는 해석은 기각하고, broker 요청은 `005930`으로 고정한다.
    pub async fn fetch_domestic_financial_summary(&self, shcode: &str) -> Result<Value> {
        let code = domestic_financial_gicode(shcode);
        self.call_tr(
            "/stock/investinfo",
            "t3320",
            serde_json::json!({"t3320InBlock": {"gicode": code}}),
        )
        .await
    }

    /// t1926 종목별 신용정보. yjrate(융자잔고율)만 credit_ratio 의미로 사용한다.
    pub async fn fetch_domestic_credit_summary(&self, shcode: &str) -> Result<Value> {
        self.call_tr(
            "/stock/credit",
            "t1926",
            serde_json::json!({"t1926InBlock": {"shcode": shcode.trim()}}),
        )
        .await
    }

    /// g3101 해외주식 현재가 상세. GSC 실시간 스냅샷에 없는 52주 고저·PER·EPS
    /// hero 필드를 보강하며 Gateway cache 뒤에서만 사용한다.
    pub async fn fetch_overseas_quote_detail(&self, exchcd: &str, symbol: &str) -> Result<Value> {
        let symbol = symbol.trim().to_ascii_uppercase();
        let exchcd = exchcd.trim();
        self.call_tr(
            "/overseas-stock/market-data",
            "g3101",
            serde_json::json!({
                "g3101InBlock": {
                    "delaygb": "R",
                    "keysymbol": format!("{exchcd}{symbol}"),
                    "exchcd": exchcd,
                    "symbol": symbol,
                }
            }),
        )
        .await
    }

    /// t1702 외인기관종목별동향 (`/stock/frgr-itt`, 초당 1): 종목 하나의 일별
    /// 주체별(12주체 + 기관계/외인계/기타계) 매매 동향. `volvalgb` 0:금액 1:수량
    /// 2:단가, `msmdgb` 0:순매수 1:매수 2:매도, `gubun` 0:일간 1:누적,
    /// `exchgubun` K:KRX N:NXT U:통합(그외 입력은 KRX 처리).
    #[cfg(test)]
    pub async fn fetch_investor_flow(
        &self,
        shcode: &str,
        fromdt: &str,
        todt: &str,
        volvalgb: &str,
        msmdgb: &str,
        gubun: &str,
        exchgubun: &str,
    ) -> Result<Vec<InvestorFlowRow>> {
        let body = serde_json::json!({
            "t1702InBlock": {
                "shcode": shcode,
                "fromdt": fromdt,
                "todt": todt,
                "volvalgb": volvalgb,
                "msmdgb": msmdgb,
                "gubun": gubun,
                "exchgubun": exchgubun,
            }
        });
        let payload = self.call_tr("/stock/frgr-itt", "t1702", body).await?;
        Ok(parse_t1702_rows(&payload))
    }

    /// t1665 기간별투자자매매추이 (`/stock/chart`, 초당 1): 시장 단위(코스피/
    /// KP200/코스닥) 전 주체 순매수 추이 + 시장지수(jisu) 동반. `market`
    /// 1:코스피 2:KP200 3:코스닥, `upcode` 001/101/301, `gubun2` 1:수치 2:누적,
    /// `gubun3` 1:일 2:주 3:월. `exchgubun`은 스펙상 선택 입력이라 Some일 때만
    /// 싣는다(미지정 시 LS 기본 KRX 문맥 유지).
    pub async fn fetch_investor_trend(
        &self,
        market: &str,
        upcode: &str,
        gubun2: &str,
        gubun3: &str,
        from_date: &str,
        to_date: &str,
        exchgubun: Option<&str>,
    ) -> Result<InvestorTrend> {
        let mut in_block = serde_json::json!({
            "market": market,
            "upcode": upcode,
            "gubun2": gubun2,
            "gubun3": gubun3,
            "from_date": from_date,
            "to_date": to_date,
        });
        if let Some(ex) = exchgubun.map(str::trim).filter(|v| !v.is_empty()) {
            in_block["exchgubun"] = Value::String(ex.to_string());
        }
        let payload = self
            .call_tr(
                "/stock/chart",
                "t1665",
                serde_json::json!({ "t1665InBlock": in_block }),
            )
            .await?;
        Ok(parse_t1665(&payload))
    }

    /// t1602 시간대별투자자매매추이 (`/stock/investor`, 초당 1): 시장 단위
    /// 시간대별 주체 순매수 행(OutBlock1 sv_xx) + 당일 누적 스냅샷(OutBlock
    /// svolume_xx). 스펙 근거(docs/broker-apis/ls-sec-openapi-tr-field-spec.json):
    /// `market` 1@코스피 2@KP200 3@코스닥, `upcode` 001/101/301, `gubun1`
    /// 1:수량 2:금액, `gubun2` 0:금일 1:전일, `gubun3` 직전대비구분(C:직전대비 —
    /// 그 외 값은 스펙 미정의, 공백이면 누적 계열로 내려오는 것을 실측),
    /// `exchgubun` K:KRX N:NXT U:통합(그외 입력은 KRX 처리), `cts_idx` 사용안함
    /// (reqExample 값 1 그대로), `cnt` 조회건수.
    ///
    /// cts_time 연속조회로 당일 전체 시간 행을 모으되, 글로벌 ≤1req/s 예산을
    /// 지키기 위해 요청당 페이지 상한(MAX_PAGES)을 둔다 — 상한에 걸리면
    /// `truncated=true`로 표시하고 모은 만큼 반환한다.
    pub async fn fetch_investor_time_trend(
        &self,
        market: &str,
        upcode: &str,
        gubun1: &str,
        gubun2: &str,
        gubun3: &str,
        exchgubun: &str,
    ) -> Result<InvestorTimeTrend> {
        const MAX_PAGES: u32 = 6;
        const PAGE_CNT: u32 = 500;
        let mut cts_time = " ".to_string();
        let mut rows: Vec<InvestorTimeRow> = Vec::new();
        let mut summary: Option<InvestorBreakdown> = None;
        let mut pages: u32 = 0;
        let mut truncated = false;
        loop {
            let body = serde_json::json!({
                "t1602InBlock": {
                    "market": market,
                    "upcode": upcode,
                    "gubun1": gubun1,
                    "gubun2": gubun2,
                    "cts_time": cts_time,
                    "cts_idx": 1,
                    "cnt": PAGE_CNT,
                    "gubun3": gubun3,
                    "exchgubun": exchgubun,
                }
            });
            let payload = self
                .call_tr_paged("/stock/investor", "t1602", body, pages > 0)
                .await?;
            pages += 1;
            let (page_rows, next_cts) = parse_t1602_page(&payload);
            // 누적 스냅샷(OutBlock svolume_xx)은 첫 페이지가 최신 기준이다.
            if summary.is_none() {
                summary = payload
                    .get("t1602OutBlock")
                    .map(|b| parse_investor_slots(b, "svolume"));
            }
            let page_empty = page_rows.is_empty();
            rows.extend(page_rows);
            // 종료: 빈 페이지 또는 연속키 소진. LS가 같은 cts를 되돌려주는
            // 경우도 무한루프가 되지 않게 페이지 상한이 최종 방어선이다.
            if page_empty || next_cts.trim().is_empty() {
                break;
            }
            if pages >= MAX_PAGES {
                truncated = true;
                break;
            }
            cts_time = next_cts;
        }
        // LS는 최신 시간부터 내려준다 — 차트 친화적으로 시간 오름차순 통일
        // (t1702/t1665와 동일 규약) + 연속조회 경계 중복 제거.
        rows.sort_by(|a, b| a.time.cmp(&b.time));
        rows.dedup_by(|a, b| a.time == b.time);
        Ok(InvestorTimeTrend {
            rows,
            summary: summary.unwrap_or_default(),
            pages,
            truncated,
        })
    }

    /// t1514 업종기간별추이 (`/indtp/market-data`, 초당 1): 업종/지수 하나의
    /// 일·주·월 추이(지수 OHLC + 등락종목수 + 외인/기관 순매수). `gubun2`
    /// 1:일 2:주 3:월, `rate_gbn` 1:거래량비중 2:거래대금비중. 연속조회(cts_date)
    /// 없이 `cnt` 건 단일 호출.
    pub async fn fetch_index_trend(
        &self,
        upcode: &str,
        gubun2: &str,
        cnt: u32,
        rate_gbn: &str,
    ) -> Result<Vec<IndexTrendRow>> {
        let body = serde_json::json!({
            "t1514InBlock": {
                "upcode": upcode,
                "gubun1": " ",
                "gubun2": gubun2,
                "cts_date": " ",
                "cnt": cnt,
                "rate_gbn": rate_gbn,
            }
        });
        let payload = self.call_tr("/indtp/market-data", "t1514", body).await?;
        Ok(parse_t1514_rows(&payload))
    }

    /// t1752 종목별상위회원사 (`/stock/exchange`, 초당 1): 기간 내 종목 하나의
    /// 상위 회원사 매도/매수/순매수/비중 + 외국계 합계(fwdvl/fwsvl).
    /// `fwgubun1` 0:전체 1:외국계만. `exchgubun`은 스펙상 선택 입력이라 Some일
    /// 때만 싣는다. 연속조회(cts_idx) 없이 첫 페이지(상위권)만.
    pub async fn fetch_top_members(
        &self,
        shcode: &str,
        traddate1: &str,
        traddate2: &str,
        fwgubun1: &str,
        exchgubun: Option<&str>,
    ) -> Result<MembersSnapshot> {
        let mut in_block = serde_json::json!({
            "shcode": shcode,
            "traddate1": traddate1,
            "traddate2": traddate2,
            "fwgubun1": fwgubun1,
            "cts_idx": 0,
        });
        if let Some(ex) = exchgubun.map(str::trim).filter(|v| !v.is_empty()) {
            in_block["exchgubun"] = Value::String(ex.to_string());
        }
        let payload = self
            .call_tr(
                "/stock/exchange",
                "t1752",
                serde_json::json!({ "t1752InBlock": in_block }),
            )
            .await?;
        Ok(parse_t1752(&payload))
    }

    /// t8424 전체업종 (`/indtp/market-data`, 초당 1): 업종코드↔업종명 전체 목록.
    pub async fn fetch_index_categories(&self) -> Result<Vec<IndexCategory>> {
        let body = serde_json::json!({ "t8424InBlock": { "gubun1": "" } });
        let payload = self.call_tr("/indtp/market-data", "t8424", body).await?;
        Ok(parse_t8424_rows(&payload))
    }

    /// t1511 업종현재가 (`/indtp/market-data`, 초당 10 — coordinator가
    /// 경유): 업종/지수 스냅샷. `upcode` 001:코스피 101:코스피200 301:코스닥
    /// 501:KRX100 (t8424 목록의 임의 업종코드도 허용).
    pub async fn fetch_index_quote(&self, upcode: &str) -> Result<IndexQuote> {
        let body = serde_json::json!({ "t1511InBlock": { "upcode": upcode } });
        let payload = self.call_tr("/indtp/market-data", "t1511", body).await?;
        parse_t1511(upcode, &payload)
            .ok_or_else(|| anyhow!("ls t1511 empty response for upcode {upcode}"))
    }
}

/// LS가 "이 토큰은 무효"라고 거부한 응답인지 판별한다(`IGW00121 유효하지 않은
/// token 입니다.`).
///
/// **로컬 캐시 만료시각은 LS쪽 유효성의 근거가 못 된다.** 스펙(3.2 접근토큰
/// 발급)상 실제 수명은 "신청일로부터 **익일 07시**"라는 고정 벽시계인데, LS가
/// 주는 `expires_in` 은 발급 시각과 무관한 **상수 83099초(23h04m59s)** 다
/// (2026-08-03 실측: 08:47:02 발급분과 09:23:03 발급분이 둘 다 83099 — 고정
/// 시각까지의 카운트다운이었다면 36분 차이가 났어야 한다).
/// 그래서 `now + expires_in` 은 07시 이전에 받은 토큰의 수명을 **과대평가**하고,
/// 저녁에 발급한 토큰은 다음날 07시에 이미 죽었는데도 캐시는 그날 21시까지
/// 살아있다고 믿는다 → 그 사이 장 전체가 이 경로로 죽는다.
/// 따라서 무효 여부는 **응답으로만** 판별하고 그때 캐시를 버린다.
/// (ls-market-feed 는 07:55 KST 일일 재접속, api-gateway 는 `Reconnect` 로 이미
/// 이 수명을 보정하고 있다 — 코어엔진에만 그 보정이 없었다.)
fn ls_token_invalid(body: &str) -> bool {
    body.contains("IGW00121") || body.contains("유효하지 않은 token")
}

/// t3518 조회구분: 0=일, 1=주, 2=월, 3=N분.
pub(crate) fn ls_overseas_index_query(timeframe: &str) -> Option<(&'static str, u32)> {
    match timeframe.trim().to_ascii_lowercase().as_str() {
        "1d" | "d" | "daily" => Some(("0", 0)),
        "1w" | "w" | "weekly" => Some(("1", 0)),
        "1mo" | "m" | "monthly" => Some(("2", 0)),
        value => value
            .strip_suffix('m')
            .and_then(|minutes| minutes.parse::<u32>().ok())
            .filter(|minutes| *minutes >= 1)
            .map(|minutes| ("3", minutes)),
    }
}

/// LS t8451 period code: 2=일 3=주 4=월 5=년 (verified live for daily).
pub(crate) fn ls_period_gubun(period: &str) -> &'static str {
    match period.to_ascii_uppercase().as_str() {
        "W" => "3",
        "M" => "4",
        "Y" => "5",
        _ => "2", // D / default
    }
}

/// YYYYMMDD → Unix-second epoch at 00:00 (UTC basis), matching the KIS candle
/// parser so LS and KIS candles share the same `ts` for a given date.
fn parse_yyyymmdd(s: &str) -> i64 {
    if s.len() != 8 {
        return 0;
    }
    let y: i32 = s[0..4].parse().unwrap_or(1970);
    let m: u32 = s[4..6].parse().unwrap_or(1);
    let d: u32 = s[6..8].parse().unwrap_or(1);
    // 일봉 ts 는 **그 날짜의 UTC 자정**이다 — 절대 시각이 아니라 "날짜" 표현이라
    // 어느 타임존에서 읽어도 날짜가 안 바뀌어야 한다. 분봉과 달리 KST 오프셋을
    // 적용하지 않는다. KST 자정으로 바꾸면 `toISOString().slice(0,10)` 로 날짜를
    // 뽑는 차트가 하루씩 밀린다(2026-05-04 -> 05-03).
    chrono::NaiveDate::from_ymd_opt(y, m, d)
        .and_then(|nd| nd.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc().timestamp())
        .unwrap_or(0)
}

fn num(row: &Value, key: &str) -> f64 {
    match row.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Parse LS `t3518` overseas-index rows. Daily+ timestamps are the represented
/// market date at UTC midnight; intraday timestamps are ET wall-clock values
/// converted to true UTC epochs through the shared US-session converter.
pub(crate) fn parse_t3518_candles(payload: &Value, timeframe: &str) -> Vec<Candle> {
    let Some(rows) = payload.get("t3518OutBlock1").and_then(Value::as_array) else {
        return Vec::new();
    };
    let intraday = ls_overseas_index_query(timeframe).is_some_and(|query| query.0 == "3");
    let mut out = rows
        .iter()
        .filter_map(|row| {
            let date = row.get("date").and_then(Value::as_str).unwrap_or_default();
            let raw_time = row.get("time").and_then(Value::as_str).unwrap_or_default();
            let time = raw_time.get(..6).unwrap_or(raw_time);
            let ts = if intraday {
                crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date, time)
            } else {
                parse_yyyymmdd(date)
            };
            (ts > 0).then(|| Candle {
                ts,
                // Official t3518 kind=S schema: the wire fields are Number(9.4),
                // but overseas-index prices have two display decimals. The
                // official 2023-06-02 NASDAQ example therefore carries
                // 132.4077 for 13,240.77. Keep volume unscaled.
                open: num(row, "open") * 100.0,
                high: num(row, "high") * 100.0,
                low: num(row, "low") * 100.0,
                close: num(row, "price") * 100.0,
                volume: num(row, "volume"),
            })
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|candle| candle.ts);
    out.dedup_by_key(|candle| candle.ts);
    out
}

/// Parse a daily/weekly/monthly LS chart `OutBlock1` (date + OHLCV). Shared by the
/// stock 통합차트 (`t8451OutBlock1`) and the 업종 chart (`t8429OutBlock1`) — both
/// carry `date`/`open`/`high`/`low`/`close`/`jdiff_vol`.
pub(crate) fn parse_ls_daily_candles(payload: &Value, block: &str) -> Vec<Candle> {
    let Some(rows) = payload.get(block).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let date = row.get("date").and_then(|v| v.as_str()).unwrap_or("");
        let ts = parse_yyyymmdd(date);
        if ts <= 0 {
            continue;
        }
        out.push(Candle {
            ts,
            open: num(row, "open"),
            high: num(row, "high"),
            low: num(row, "low"),
            close: num(row, "close"),
            volume: num(row, "jdiff_vol"),
        });
    }
    out
}

/// t8451 **0행 페이지**가 "확정 빈"(그 코드/축/구간에 자료가 없다는 정상 답)인가.
///
/// 참 = `00000`(실측: 명단 밖 NXT 코드에 HTTP 200 + rsp_cd 00000 + "해당자료가
/// 없습니다" + 0행) 또는 `IGW40011`(조회할 자료 없음). 그 밖 — 비정상 rsp_cd,
/// rsp_cd 없는 파싱 불가 본문 — 은 실패로 승격해야 한다. 이 구분이 무너지면
/// `series_fetch::classify_bucket_rows` 의 "단일 축 성공+0행 = 확정 빈 축" 계약이
/// 장애를 참말로 둔갑시킨다(규칙 12/13).
fn zero_row_page_is_genuine_empty(rsp_cd: &str) -> bool {
    matches!(rsp_cd, "00000" | "IGW40011")
}

pub fn parse_t8451_candles(payload: &Value) -> Vec<Candle> {
    parse_ls_daily_candles(payload, "t8451OutBlock1")
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg(test)]
pub enum T8451MetadataState {
    Missing,
    Blank,
    Zero,
    Valid,
    Invalid,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[cfg(test)]
pub struct T8451MetadataField {
    pub state: T8451MetadataState,
    pub raw: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[cfg(test)]
pub struct T8451SessionMetadata {
    pub header_present: bool,
    pub krx_fm_s_time: T8451MetadataField,
    pub krx_fm_e_time: T8451MetadataField,
    pub krx_fm_dshmin: T8451MetadataField,
    pub krx_am_s_time: T8451MetadataField,
    pub krx_am_e_time: T8451MetadataField,
    pub krx_am_dshmin: T8451MetadataField,
}

/// Reads only t8451's response header block. This metadata does not change the
/// candle rows and is not copied to t8452/t8453 before their wire is verified.
#[cfg(test)]
pub fn parse_t8451_session_metadata(payload: &Value) -> T8451SessionMetadata {
    let header = payload.get("t8451OutBlock").and_then(Value::as_object);
    let field = |name, kind| parse_t8451_metadata_field(header.and_then(|h| h.get(name)), kind);
    T8451SessionMetadata {
        header_present: header.is_some(),
        krx_fm_s_time: field("krx_fm_s_time", T8451MetadataKind::Hhmmss),
        krx_fm_e_time: field("krx_fm_e_time", T8451MetadataKind::Hhmmss),
        krx_fm_dshmin: field("krx_fm_dshmin", T8451MetadataKind::Dshmin),
        krx_am_s_time: field("krx_am_s_time", T8451MetadataKind::Hhmmss),
        krx_am_e_time: field("krx_am_e_time", T8451MetadataKind::Hhmmss),
        krx_am_dshmin: field("krx_am_dshmin", T8451MetadataKind::Dshmin),
    }
}

#[derive(Clone, Copy)]
#[cfg(test)]
enum T8451MetadataKind {
    Hhmmss,
    Dshmin,
}

#[cfg(test)]

fn parse_t8451_metadata_field(
    value: Option<&Value>,
    kind: T8451MetadataKind,
) -> T8451MetadataField {
    let Some(value) = value else {
        return T8451MetadataField {
            state: T8451MetadataState::Missing,
            raw: None,
        };
    };
    let Some(raw) = value.as_str() else {
        return T8451MetadataField {
            state: T8451MetadataState::Invalid,
            raw: Some(value.to_string()),
        };
    };
    let state = if raw.trim().is_empty() {
        T8451MetadataState::Blank
    } else {
        match kind {
            T8451MetadataKind::Hhmmss if raw == "000000" => T8451MetadataState::Zero,
            T8451MetadataKind::Dshmin if raw == "00" => T8451MetadataState::Zero,
            T8451MetadataKind::Hhmmss if valid_hhmmss(raw) => T8451MetadataState::Valid,
            T8451MetadataKind::Dshmin
                if raw.len() == 2 && raw.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                T8451MetadataState::Valid
            }
            _ => T8451MetadataState::Invalid,
        }
    };
    T8451MetadataField {
        state,
        raw: Some(raw.to_string()),
    }
}

#[cfg(test)]

fn valid_hhmmss(raw: &str) -> bool {
    raw.len() == 6
        && raw.bytes().all(|byte| byte.is_ascii_digit())
        && raw[0..2].parse::<u8>().is_ok_and(|hour| hour <= 23)
        && raw[2..4].parse::<u8>().is_ok_and(|minute| minute <= 59)
        && raw[4..6].parse::<u8>().is_ok_and(|second| second <= 59)
}

/// YYYYMMDD + HHMMSS → Unix-second epoch, matching the minute-bucket `ts` the live
/// path builds (main.rs aggregate_intraday_candles) so store and live minute bars
/// share the same `ts` basis.
fn parse_yyyymmdd_hhmmss(date: &str, time: &str) -> i64 {
    if date.len() != 8 {
        return 0;
    }
    let y: i32 = date[0..4].parse().unwrap_or(1970);
    let m: u32 = date[4..6].parse().unwrap_or(1);
    let d: u32 = date[6..8].parse().unwrap_or(1);
    let t = time.trim();
    let (hh, mi, ss): (u32, u32, u32) = if t.len() >= 6 {
        (
            t[0..2].parse().unwrap_or(0),
            t[2..4].parse().unwrap_or(0),
            t[4..6].parse().unwrap_or(0),
        )
    } else if t.len() == 4 {
        (
            t[0..2].parse().unwrap_or(0),
            t[2..4].parse().unwrap_or(0),
            0,
        )
    } else {
        (0, 0, 0)
    };
    // LS 가 주는 날짜·시각은 KST 벽시계다 — 절대 시각으로 바꿔 저장한다.
    chrono::NaiveDate::from_ymd_opt(y, m, d)
        .and_then(|nd| nd.and_hms_opt(hh.min(23), mi.min(59), ss.min(59)))
        .map(crate::candle::kst_naive_to_epoch)
        .unwrap_or(0)
}

/// Parse an N-minute LS chart `OutBlock1` (date+time + OHLCV). Shared by the stock
/// 통합차트 (`t8452OutBlock1`) and the 업종 chart (`t8409OutBlock1`).
pub(crate) fn parse_ls_minute_candles(payload: &Value, block: &str) -> Vec<Candle> {
    let Some(rows) = payload.get(block).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let date = row.get("date").and_then(|v| v.as_str()).unwrap_or("");
        let time = row.get("time").and_then(|v| v.as_str()).unwrap_or("");
        let ts = parse_yyyymmdd_hhmmss(date, time);
        if ts <= 0 {
            continue;
        }
        out.push(Candle {
            ts,
            open: num(row, "open"),
            high: num(row, "high"),
            low: num(row, "low"),
            close: num(row, "close"),
            volume: num(row, "jdiff_vol"),
        });
    }
    out
}

pub fn parse_t8452_candles(payload: &Value) -> Vec<Candle> {
    parse_ls_minute_candles(payload, "t8452OutBlock1")
}

fn text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------
// 해외주식(미장) 차트 타입 + 파서 — g3203 / g3204
// ---------------------------------------------------------------------------

/// 해외 차트 TR 한 페이지의 행 수. 비압축 상한이 500이고 OpenAPI 는 압축을
/// 제공하지 않는다(DOC:6600 · DOC:11131 국내 동형 TR 의 온전한 렌더; 해외 행
/// DOC:22245 는 열 폭에서 `"비압축:5"` 로 잘려 있다).
pub(crate) const OVERSEAS_CHART_PAGE_ROWS: u32 = 500;
/// 같은 커서 재시도 상한. 초과하면 Err — 조용한 부분 성공을 만들지 않는다.
const OVERSEAS_CHART_MAX_THROTTLE_RETRIES: u32 = 8;

/// LS REST 페이지 한 장 — 본문 + **응답 헤더의 `tr_cont`**.
///
/// 헤더를 따로 들고 오는 이유: `tr_cont`(연속거래여부)는 명세가 정의한 유일한
/// 공식 종료 신호인데 **본문에는 없다.** 실측(2026-08-09, g3204/t8451 4콜):
/// `body.tr_cont = null`, 응답 헤더 `tr_cont = 'Y'/'N'`. 종전 구현은
/// `resp.text()` 로 본문만 소비하고 헤더를 버려서 이 신호를 한 번도 못 봤다.
struct OverseasPage {
    payload: Value,
    /// 응답 헤더 `tr_cont` 원문. **빈 문자열은 "LS 가 말하지 않았다"** 이지
    /// "계속하라"가 아니다 — 판정은 커서 규칙으로 넘어간다.
    tr_cont: String,
    /// 다음 연속조회에 그대로 돌려보낼 응답 `tr_cont_key`.
    tr_cont_key: String,
    http_status: u16,
    response_at: String,
    attempts: u32,
    raw_response: String,
}

pub(crate) struct IngestionPage {
    pub payload: Value,
    pub tr_cont: String,
    pub tr_cont_key: String,
    pub http_status: u16,
    pub response_at: String,
    pub retries: u32,
    pub raw_response: String,
}

#[derive(Default)]
struct OverseasFutureMasterAccumulator {
    payload: Option<Value>,
    pages: u32,
    continuation_key: String,
}

impl OverseasFutureMasterAccumulator {
    /// 한 o3101 페이지를 병합하고 다음 페이지 필요 여부를 반환한다.
    /// o3101에는 본문 cursor가 없으므로 명세 헤더 `Y`만 continuation 근거다.
    fn absorb(&mut self, page: OverseasPage) -> Result<bool> {
        let OverseasPage {
            payload,
            tr_cont,
            tr_cont_key,
            ..
        } = page;
        merge_o3101_payload(&mut self.payload, payload)?;
        self.pages += 1;
        let continuation = match tr_cont.trim().to_ascii_uppercase().as_str() {
            "Y" => true,
            "N" | "" => false,
            other => return Err(anyhow!("ls o3101 invalid tr_cont header: {other}")),
        };
        if continuation && tr_cont_key.trim().is_empty() {
            return Err(anyhow!(
                "ls o3101 tr_cont=Y without the required tr_cont_key"
            ));
        }
        self.continuation_key = tr_cont_key;
        if continuation && self.pages >= OVERSEAS_FUTURE_MASTER_MAX_PAGES {
            return Err(anyhow!(
                "ls o3101 still continued after {} pages; refusing partial master",
                OVERSEAS_FUTURE_MASTER_MAX_PAGES
            ));
        }
        Ok(continuation)
    }

    fn finish(self) -> OverseasFutureMasterFetch {
        OverseasFutureMasterFetch {
            payload: self.payload.unwrap_or(Value::Null),
            pages: self.pages,
        }
    }
}

fn merge_o3101_payload(merged: &mut Option<Value>, page: Value) -> Result<()> {
    if page.is_null() {
        if merged.is_none() {
            *merged = Some(Value::Null);
        }
        return Ok(());
    }
    if !page.get("o3101OutBlock").is_some_and(Value::is_array) {
        return Err(anyhow!("ls o3101 response missing array o3101OutBlock"));
    }
    if merged.as_ref().is_none_or(Value::is_null) {
        *merged = Some(page);
        return Ok(());
    }
    let target = merged
        .as_mut()
        .and_then(|value| value.get_mut("o3101OutBlock"))
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("ls o3101 merged master lost o3101OutBlock"))?;
    let mut rows = page
        .get("o3101OutBlock")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    target.append(&mut rows);
    Ok(())
}

/// 해외 차트 페이지 POST 한 번의 결과 분류.
enum OverseasPageOutcome {
    /// 정상 페이지 본문 + 응답 헤더.
    Page(OverseasPage),
    /// `IGW40011` — 그 종목/구간에 자료가 없다(정상 종료).
    NoData(u32),
    /// throttle / non-2xx / 네트워크 오류 — 같은 커서로 재시도해야 한다.
    Throttled { message: String, attempts: u32 },
}

/// 해외 차트 walk 이 "더 없다"로 끝난 **근거**. 값의 순서가 곧 신뢰도 순서다.
///
/// 이 열거형이 있어야 백필 체크포인트가 "왜 완료인가"를 검증 가능한 형태로
/// 남긴다 — 종전에는 `truncated: bool` 하나뿐이라 "데이터는 다 받았는데 라벨만
/// 절단"인 상태를 구분할 수 없었다(2026-08-09 43키 오라벨 사고).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndSignal {
    /// **1급.** 응답 헤더 `tr_cont=N`. 명세(`docs/broker-apis/`
    /// `ls-sec-openapi-tr-field-spec-ko.md` g3204 응답 "연속거래여부 Y:연속○ N:연속×")
    /// 가 정의한 유일한 공식 필드다.
    TrContN,
    /// **2급.** 커서 센티널 `99999999`/`999999` — 해외 TR(g3203/g3204) 전용.
    CursorSentinel,
    /// 구 원장 역직렬화 호환 전용. N1부터 빈 커서는 종료 증명으로 생성하지 않는다.
    CursorEmpty,
    /// 구 원장 역직렬화 호환 전용. N1부터 정체 커서는 종료 증명으로 생성하지 않는다.
    CursorStalled,
    /// 0행 응답 또는 `IGW40011`("해당 자료가 없습니다").
    NoData,
}

/// 응답 헤더에서 `tr_cont`(연속거래여부)를 꺼낸다. 없으면 빈 문자열 —
/// **"계속하라"가 아니라 "LS 가 말하지 않았다"** 이고, 판정은 커서로 넘어간다.
///
/// 순수 함수로 떼어 둔 이유: 본문이 아니라 헤더를 읽는다는 사실 자체가 이번
/// 수정의 핵심인데, 네트워크 없이는 그 경로를 테스트할 수 없기 때문이다.
pub(crate) fn tr_cont_header(headers: &reqwest::header::HeaderMap) -> String {
    headers
        .get("tr_cont")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn tr_cont_key_header(headers: &reqwest::header::HeaderMap) -> String {
    headers
        .get("tr_cont_key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// 이 연속키가 "더 없다"를 뜻하는 **센티널**인가.
///
/// 실측(2026-08-09): g3204/g3203 은 마지막 페이지에서 `cts_date="99999999"` 를
/// 준다. t8451/t8452 는 빈 문자열이다.
///
/// # 판정은 `cts_date` 에만 적용한다 — 보조 커서는 신호가 아니다
/// 같은 실측에서 **`cts_info` 는 계속 페이지에서도 `999999`** 였다:
/// `D 1985~today page1` 은 `rows=500`, 헤더 `tr_cont='Y'`, `cts_date='20240808'`
/// 인데 `cts_info='999999'` 다. 보조 커서까지 센티널로 보면 **모든 g3204 walk 이
/// 1페이지(500행)에서 끝나** 일봉이 조용히 2년치로 잘린다. `cts_time` 도 같은
/// 이유로 신뢰하지 않는다(마지막 페이지에서 `999999` 인 것은 관측했지만 계속
/// 페이지에서 무엇인지 확인된 바 없다 — 확인 안 된 값을 종료 신호로 쓰지 않는다).
/// 추가 실측(g3203 82AAPL 1m, `sdate=20070101`): 계속 페이지의 `cts_time` 은
/// `092900` 이라 애초에 센티널 모양이 아니다.
///
/// # 이 판정이 없으면 무한 루프다
/// 센티널을 그대로 되돌려 보내면 LS 는 그것을 "처음부터"로 읽어 **요청 구간의 첫
/// 페이지를 다시 준다.** AAPL D `[19850101, 20140401]` walk 실측:
/// `500행(20120404..20140401) → 316행(20110103..20120403) → 500행 → 316행 …`
/// 이고 커서는 `20120403 ↔ 99999999` 로 **번갈아** 온다. 그래서 종전의
/// "빈 커서 / 제자리 커서" 판정에는 영원히 걸리지 않고 `max_pages` 를 전부 태운 뒤
/// `truncated=true` 로 나갔다 — 데이터는 이미 다 받았는데 라벨만 거짓인 상태다.
pub(crate) fn cursor_is_sentinel(v: &str) -> bool {
    let t = v.trim();
    // 6자리 이상 전부 '9'. 실제 값은 8자리(cts_date) / 6자리(cts_info·cts_time)다.
    !t.is_empty() && t.len() >= 6 && t.bytes().all(|b| b == b'9')
}

/// 한 페이지를 받은 뒤의 계속/종료 판정. **네 walk(t8451/t8452/g3203/g3204)가
/// 공유할 수 있는 순수 함수**라 고정 픽스처로 테스트한다.
///
/// 우선순위:
///  1. 0행 → `NoData`(커서를 볼 것도 없다).
///  2. 응답 헤더 `tr_cont=N` → LS 가 명세 필드로 끝을 알렸다.
///  3. `cts_date` 센티널 → 되돌려 보내면 리셋되므로 **반드시 여기서 끊는다.**
///  4. 빈 커서 / 제자리 커서 → 오류. 둘은 응답 불완전 또는 pagination 결함이며
///     N1 진실성 계약상 유효한 종료 증명을 만들 수 없다.
///
/// `next_cursor`/`prev_cursor` 는 `(주 커서, 보조 커서)` = `(cts_date, cts_info)`
/// 또는 `(cts_date, cts_time)` 이다. **센티널은 주 커서에서만 본다**
/// ([`cursor_is_sentinel`] 문서: 보조 커서는 계속 페이지에서도 `999999` 다).
/// 보조 커서는 "제자리" 판정에만 참여한다.
///
/// `tr_cont_header` 가 비면 2번을 **건너뛴다** — 헤더가 없다는 사실만으로
/// 계속/종료를 단정하지 않고 커서 규칙으로 폴백한다.
pub(crate) fn continuation_after_page(
    tr_cont_header: &str,
    rows_len: usize,
    next_cursor: (&str, &str),
    prev_cursor: (&str, &str),
) -> Result<Option<EndSignal>> {
    if rows_len == 0 {
        return Ok(Some(EndSignal::NoData));
    }
    if tr_cont_header.trim().eq_ignore_ascii_case("N") {
        return Ok(Some(EndSignal::TrContN));
    }
    if cursor_is_sentinel(next_cursor.0) {
        return Ok(Some(EndSignal::CursorSentinel));
    }
    if next_cursor.0.trim().is_empty() {
        return Err(anyhow!(
            "positive-row page lost its primary continuation cursor"
        ));
    }
    if next_cursor == prev_cursor {
        return Err(anyhow!(
            "positive-row page returned a stalled continuation cursor"
        ));
    }
    Ok(None)
}

/// 해외 차트 walk 이 **같은 커서 재시도를 소진**해 끝났다 — 히스토리의 끝이 아니라
/// 일시 장애다. 호출부(`us_candle_store`)가 `anyhow` 체인에서 downcast 해
/// `TransientExhausted` 로 분류하고 **완료로 찍지 않는다.**
///
/// # HTTP 500 을 "끝"으로 승격시키지 않는 이유 (실측 2026-08-09)
/// 사용자 보고로는 t8452 `[20250106,20250110]` 이 HTTP 500 이었는데, 부하 없는
/// 시각에 같은 요청을 2회 보내면 **둘 다 HTTP 200 + rsp_cd=00000 + 0행**이다.
/// 그 500 은 구간의 성질이 아니라 계정 전역 1.1초 게이트의 동시 경합이었다.
/// 500 을 끝으로 읽으면 부하 있는 시간대의 백필이 조용히 얕게 "완료"된다.
///
/// 반대로 "없는 과거를 영원히 두드린다"는 걱정은 성립하지 않는다 — 자료가 없는
/// 구간의 응답은 500 이 아니라 **200 + 0행**이기 때문이다(1930~1940 g3204,
/// 2025-01/2026-01 g3203, 2025-01 t8452 전부 200 + 0행). 종료는 언제나 200
/// 경로에서 판정되고, 500 은 순수하게 재시도 문제로 남는다.
#[derive(Debug, Clone)]
pub struct OverseasThrottleExhausted {
    pub tr: String,
    /// `82AAPL/D` 처럼 어떤 종목·주기였나.
    pub target: String,
    /// 소진 시점까지 받은 데이터 페이지 수.
    pub pages: u32,
    pub retries: u32,
    /// 마지막 응답 본문 앞부분(진단용).
    pub last_body: String,
}

impl std::fmt::Display for OverseasThrottleExhausted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ls {} throttled/errored persistently for {} (page {}, {}회 재시도): {}",
            self.tr, self.target, self.pages, self.retries, self.last_body
        )
    }
}

impl std::error::Error for OverseasThrottleExhausted {}

/// 해외 차트 봉 한 개. **국장 [`Candle`] 과 달리 현지 벽시계 원문을 함께 들고 간다.**
///
/// 프론트가 타임존을 다시 계산하지 않게 하려는 것이다 — 지금 미장 상세차트는
/// `overseas-market.ts:383-396 toKstTimestamp()` 가 KIS `xhms`(현지=ET)를 `+09:00`
/// 으로 붙여 13/14시간 어긋난 epoch 를 만든다. 서버가 `ts`(절대 시각)와
/// `local_date`/`local_time`(현지 원문)을 **둘 다** 주면 그 계산 자체가 사라진다.
#[derive(Debug, Clone, serde::Serialize)]
pub struct OverseasCandle {
    /// 절대 epoch(초). 분봉은 현지 벽시계를 `America/New_York` 로 환산한 값,
    /// 일봉 계열은 그 날짜의 UTC 자정(국장 일봉과 같은 규약).
    pub ts: i64,
    /// LS 가 준 `date` 원문(현지 일자 YYYYMMDD).
    pub local_date: String,
    /// LS 가 준 `loctime` 원문(현지 시각 HHMMSS). 일봉 계열은 빈 문자열.
    pub local_time: String,
    /// 거래일(YYYY-MM-DD). 야간 주간거래(ET 20:00~)는 **익일 거래일**에 속하므로
    /// `local_date` 와 다를 수 있다 — 그래야 오버나이트 시계열이 자정에서 두 조각
    /// 나지 않는다(계약본 `trading_date` 규약).
    pub trading_date: String,
    /// 현지 시각으로 판정한 세션 코드
    /// (`daytime`/`premarket`/`regular`/`after`/`closed`, 계약본 값).
    /// 일봉 계열이거나 시각이 깨졌으면 `None` — **추측해서 채우지 않는다.**
    pub session: Option<&'static str>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// 분봉 `exevol`(체결량) / 일봉 `volume`(거래량).
    pub volume: f64,
    /// 거래대금(`amount`). g3203/g3204 모두 제공.
    pub amount: f64,
}

/// 해외 차트 조회 1회의 결과 — 봉 + **그 종목·그 날의 장 운영 구간 헤더**.
///
/// LS 에는 미장 세션 시간표 TR 이 없다(해외 섹션 TR 전수 확인). 대신
/// `g3202/g3203/g3204` OutBlock 의 `s_time`/`e_time`(현지 HHMMSS)과 `timediff`
/// (시차)가 그 종목의 장 운영 구간을 실려 준다 — 미장 캘린더의 부분 대체재라
/// 버리지 않고 그대로 위로 올린다(조기폐장 감지 등).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct OverseasChartFetch {
    pub request_generation: u64,
    pub first_page_requested_at: Option<i64>,
    pub completed_at: Option<i64>,
    pub requested_start_date: String,
    pub parse_errors: usize,
    /// 사용한 TR 코드(`g3203` / `g3204`).
    pub tr: String,
    /// g3204 에 보낸 주기구분. g3203 은 빈 문자열.
    pub gubun: String,
    pub candles: Vec<OverseasCandle>,
    /// OutBlock `s_time` — 장시작시간(현지 HHMMSS).
    pub market_open_local: String,
    /// OutBlock `e_time` — 장종료시간(현지 HHMMSS).
    pub market_close_local: String,
    /// OutBlock `timediff` — 시차. 원문 그대로 올린다(해석하지 않는다).
    pub timediff: String,
    /// 실제로 받은 페이지 수(호출 비용 가시화용 — 페이지 1개 = LS 예산 1.1초).
    pub pages: u32,
    /// 페이지 상한에 걸려 더 남았을 수 있다. 화면이 "전부"라고 말하지 않게 한다.
    ///
    /// **파생 필드다** — `end_signal.is_none() && !reached_floor`. 진실은
    /// [`Self::end_signal`] 하나이고 이 bool 은 읽기 경로 호환용으로 남긴다.
    pub truncated: bool,
    /// **LS 가 "더 없다"고 답한 근거.** `Some` 이면 페이지 상한과 무관하게 끝난
    /// 것이므로 그 walk 은 완료다. `None` 이면 상한/예산이 끊은 것이라 미완이다.
    ///
    /// 종전 `truncated: bool` 로는 "데이터는 다 받았는데 커서 리셋 때문에 상한을
    /// 태운" 상태와 "정말 더 남은" 상태를 구분할 수 없었다.
    pub end_signal: Option<EndSignal>,
    /// 요청 하한(`stop_before_local_date`)보다 이른 봉이 실제로 왔다 — 우리가 정한
    /// 바닥에 닿은 것이므로 이것도 정상 종료다. `end_signal` 과 독립이다
    /// (LS 가 더 줄 수 있어도 우리가 그만 받은 경우).
    pub reached_floor: bool,
    /// LS 가 `IGW40011` 또는 첫 페이지 0행으로 "자료 없음"을 답했다.
    /// **실패로 인한 공백과 구분하기 위한 필드다.**
    pub genuine_empty: bool,
}

impl OverseasChartFetch {
    fn new(tr: &str) -> Self {
        Self {
            tr: tr.to_string(),
            ..Default::default()
        }
    }

    /// OutBlock 헤더(장 운영 구간·시차)를 처음 본 값으로 채운다. 연속 페이지가
    /// 같은 값을 반복해도 덮어쓰지 않는다.
    fn absorb_header(&mut self, payload: &Value, block: &str) {
        let ob = payload.get(block);
        if self.market_open_local.is_empty() {
            self.market_open_local = block_text(ob, "s_time");
        }
        if self.market_close_local.is_empty() {
            self.market_close_local = block_text(ob, "e_time");
        }
        if self.timediff.is_empty() {
            self.timediff = block_text(ob, "timediff");
        }
    }

    /// 오름차순 정렬 + ts 중복 제거. 연속 페이지가 겹쳐도 같은 분이 두 번 실리지
    /// 않게 한다(국장 walk 의 `sort_by_key` + `dedup_by_key` 와 같은 규약).
    fn finish(&mut self) {
        self.candles.sort_by_key(|c| c.ts);
        self.candles.dedup_by_key(|c| c.ts);
    }

    /// 분봉 전용 마무리 — **라벨 규약을 여기(페치 경계)에서 되돌린 뒤** 정렬·중복
    /// 제거한다.
    ///
    /// # 왜 파서가 아니라 여기인가
    /// [`parse_g3203_candles`] 는 LS 원문(**구간 끝** 라벨)을 무보정으로 옮기는
    /// 계층이고, 그 계약은 `ls_overseas_chart::ls_raw_g3203_labels_are_interval_end`
    /// 가 지킨다. 보정을 파서에 넣으면 이중 보정(= `-2*ncnt분`)이 열린다.
    ///
    /// # 왜 라우트가 아니라 여기인가
    /// 종전에는 라우트 핸들러(`ls_overseas_chart::ls_overseas_candles`)가 보정했다.
    /// 그러면 **`fetch_overseas_minute_chart` 를 직접 부르는 다른 호출자**(미장 캔들
    /// 스토어 라이터 `us_candle_store`, 앞으로 생길 누구든)는 LS 원문 끝 라벨을
    /// 그대로 받는다. 그 값을 스토어에 쓰면 화면이 그리는 모든 것과 정확히 한 주기
    /// 어긋난 채 아무 경고 없이 쌓인다 — 봉 **개수**는 같아서(정규장 390봉) 카운트로
    /// 드러나지 않고, 개장 물량이 프리마켓 마지막 봉으로, 종가 크로스가 애프터 첫
    /// 봉으로 간다(실측 2026-08-07 AAPL). 그래서 보정 지점을 페치 경계로 올려
    /// **모든 호출자가 자동으로 시작 라벨을 받게** 한다.
    ///
    /// 정렬 전에 보정하는 이유: 보정은 전 봉을 같은 폭만큼 미는 단조 변환이라
    /// 순서가 바뀌지 않지만, "보정된 값으로 dedup 한다"는 순서를 명시해 둔다.
    pub(crate) fn finish_minute(&mut self, ncnt: u32) {
        crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(&mut self.candles, ncnt);
        self.finish();
    }
}

/// OutBlock(객체) 안의 문자열 필드. 블록이 없으면 빈 문자열.
fn block_text(block: Option<&Value>, key: &str) -> String {
    block.map(|b| text(b, key)).unwrap_or_default()
}

/// `g3203OutBlock1`(해외 N분) → 봉. `date` + `loctime`(현지) 을 그대로 보존하고
/// `ts` 만 `America/New_York` 로 환산한다. 거래량 필드는 `exevol` 이다 —
/// 국장 파서의 `jdiff_vol` 을 쓰면 전 행이 0 이 된다.
pub fn parse_g3203_candles(payload: &Value) -> Vec<OverseasCandle> {
    let Some(rows) = payload.get("g3203OutBlock1").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let local_date = text(row, "date");
        let local_time = text(row, "loctime");
        let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(&local_date, &local_time);
        if ts <= 0 {
            continue;
        }
        // 세션·거래일은 계약본 판정기 하나로만 만든다(us_session). 여기서 시각을
        // 다시 비교하면 그게 곧 다섯 번째 시간표가 된다.
        let state = crate::us_session::from_local(&local_date, &local_time);
        out.push(OverseasCandle {
            ts,
            session: state.as_ref().map(|s| s.code),
            trading_date: state
                .map(|s| s.trading_date)
                .unwrap_or_else(|| local_date.clone()),
            local_date,
            local_time,
            open: num(row, "open"),
            high: num(row, "high"),
            low: num(row, "low"),
            close: num(row, "close"),
            volume: num(row, "exevol"),
            amount: num(row, "amount"),
        });
    }
    out
}

// Raw shape and numeric failures must survive the permissive legacy parser.
fn g3203_parse_errors(payload: &Value, rows: &[OverseasCandle]) -> usize {
    let Some(raw) = payload["g3203OutBlock1"].as_array() else {
        return 1;
    };
    let malformed = raw
        .iter()
        .filter(|r| {
            ["open", "high", "low", "close", "exevol"].iter().any(|k| {
                let v = &r[*k];
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
                    .is_none_or(|v| !v.is_finite())
            })
        })
        .count();
    raw.len().saturating_sub(rows.len())
        + malformed
        + rows
            .iter()
            .filter(|r| {
                r.open <= 0.0
                    || r.low <= 0.0
                    || r.close <= 0.0
                    || r.high < r.low
                    || r.high < r.open.max(r.close)
                    || r.low > r.open.min(r.close)
                    || r.volume < 0.0
            })
            .count()
}

/// `g3204OutBlock1`(해외 일·주·월·년) → 봉. 시각이 없으므로 `local_time` 은 빈
/// 문자열이고 `session` 은 `None` 이다(일봉에 세션 라벨을 지어내지 않는다).
pub fn parse_g3204_candles(payload: &Value) -> Vec<OverseasCandle> {
    let Some(rows) = payload.get("g3204OutBlock1").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let local_date = text(row, "date");
        let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(&local_date, "");
        if ts <= 0 {
            continue;
        }
        // 일봉 계열의 거래일은 그 날짜 자체다(야간 이월 개념이 없다).
        let trading_date = crate::us_session::hyphenate_yyyymmdd(&local_date);
        out.push(OverseasCandle {
            ts,
            local_date,
            local_time: String::new(),
            trading_date,
            session: None,
            open: num(row, "open"),
            high: num(row, "high"),
            low: num(row, "low"),
            close: num(row, "close"),
            volume: num(row, "volume"),
            amount: num(row, "amount"),
        });
    }
    out
}

/// 주체별 매매 값 묶음. t1702(tjj00xx)와 t1665(sv_xx/sa_xx)가 같은 주체 슬롯
/// 체계를 쓰므로 응답 스키마를 하나로 통일한다 — 게이트웨이가 KIS 투자자별
/// 필드와 매핑할 때 이 이름만 보면 된다.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct InvestorBreakdown {
    /// 사모펀드 (t1702 tjj0000 / t1665 _00)
    pub private_fund: f64,
    /// 증권 (tjj0001 / _01)
    pub securities: f64,
    /// 보험 (tjj0002 / _02)
    pub insurance: f64,
    /// 투신 (tjj0003 / _03)
    pub invest_trust: f64,
    /// 은행 (tjj0004 / _04)
    pub bank: f64,
    /// 종금 (tjj0005 / _05)
    pub merchant_bank: f64,
    /// 기금 (tjj0006 / _06)
    pub pension_fund: f64,
    /// 기타법인/기타 (tjj0007 / _07)
    pub other_corp: f64,
    /// 개인 (tjj0008 / _08)
    pub individual: f64,
    /// 등록외국인 (tjj0009 / _09)
    pub foreign_registered: f64,
    /// 미등록외국인 (tjj0010 / _10)
    pub foreign_unregistered: f64,
    /// 국가외/국가 (tjj0011 / _11)
    pub state_org: f64,
    /// 외인계 = 등록+미등록 (tjj0016 / _17)
    pub foreign_total: f64,
    /// 기관계 (tjj0018 / _18)
    pub institution_total: f64,
    /// 기타계 = 기타+국가 (tjj0017[예시]=amt0017[스펙] / _99)
    pub other_total: f64,
}

/// t1702 외인기관종목별동향 1행(일별).
#[derive(Debug, Clone, serde::Serialize)]
pub struct InvestorFlowRow {
    /// YYYYMMDD
    pub date: String,
    pub close: f64,
    /// 전일대비구분 (KIS sign 계열과 동일한 1~5 부호)
    pub sign: String,
    pub change: f64,
    /// 등락율 %
    pub diff_pct: f64,
    pub volume: f64,
    /// 거래대금
    pub value: f64,
    /// 주체별 값 (요청한 volvalgb/msmdgb 단위 그대로)
    pub investors: InvestorBreakdown,
}

#[cfg(test)]

pub fn parse_t1702_rows(payload: &Value) -> Vec<InvestorFlowRow> {
    let Some(rows) = payload.get("t1702OutBlock1").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out: Vec<InvestorFlowRow> = rows
        .iter()
        .map(|row| InvestorFlowRow {
            date: text(row, "date"),
            close: num(row, "close"),
            sign: text(row, "sign"),
            change: num(row, "change"),
            diff_pct: num(row, "diff"),
            volume: num(row, "volume"),
            value: num(row, "value"),
            investors: InvestorBreakdown {
                private_fund: num(row, "tjj0000"),
                securities: num(row, "tjj0001"),
                insurance: num(row, "tjj0002"),
                invest_trust: num(row, "tjj0003"),
                bank: num(row, "tjj0004"),
                merchant_bank: num(row, "tjj0005"),
                pension_fund: num(row, "tjj0006"),
                other_corp: num(row, "tjj0007"),
                individual: num(row, "tjj0008"),
                foreign_registered: num(row, "tjj0009"),
                foreign_unregistered: num(row, "tjj0010"),
                state_org: num(row, "tjj0011"),
                foreign_total: num(row, "tjj0016"),
                institution_total: num(row, "tjj0018"),
                // 스펙 문서는 amt0017(기타계), 실측 예시는 tjj0017 — 둘 다 수용.
                other_total: if row.get("tjj0017").is_some() {
                    num(row, "tjj0017")
                } else {
                    num(row, "amt0017")
                },
            },
        })
        .collect();
    // LS는 최신일 우선으로 내려주지만 응답은 date 오름차순으로 통일(차트 친화,
    // t1665/t1514와 동일 규약).
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

/// t1665 기간별투자자매매추이 1행(일/주/월). `volume`=수량(sv_xx),
/// `amount`=금액(sa_xx), `index_value`=해당 구간 시장지수(jisu).
#[derive(Debug, Clone, serde::Serialize)]
pub struct InvestorTrendRow {
    /// YYYYMMDD
    pub date: String,
    /// 시장지수 (t1665 jisu — 코스피는 포인트*100 스케일로 내려오는 예시 존재,
    /// 게이트웨이에서 표기 스케일 결정)
    pub index_value: f64,
    pub volume: InvestorBreakdown,
    pub amount: InvestorBreakdown,
}

/// t1665 응답(시장 식별 + 행들).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct InvestorTrend {
    /// t1665OutBlock.mcode
    pub market_code: String,
    /// t1665OutBlock.mname
    pub market_name: String,
    /// date 오름차순 정렬
    pub rows: Vec<InvestorTrendRow>,
}

/// `{prefix}_{슬롯}` 형태의 주체 슬롯 필드를 InvestorBreakdown으로 파싱한다.
/// t1665(sv_xx/sa_xx)와 t1602(OutBlock1 sv_xx, OutBlock svolume_xx)가 같은
/// 슬롯 체계(00~18)를 공유한다 — t1602에는 09/10/99 슬롯이 없어 0으로 남는다.
fn parse_investor_slots(row: &Value, prefix: &str) -> InvestorBreakdown {
    let f = |slot: &str| num(row, &format!("{prefix}_{slot}"));
    InvestorBreakdown {
        private_fund: f("00"),
        securities: f("01"),
        insurance: f("02"),
        invest_trust: f("03"),
        bank: f("04"),
        merchant_bank: f("05"),
        pension_fund: f("06"),
        other_corp: f("07"),
        individual: f("08"),
        foreign_registered: f("09"),
        foreign_unregistered: f("10"),
        state_org: f("11"),
        foreign_total: f("17"),
        institution_total: f("18"),
        other_total: f("99"),
    }
}

pub fn parse_t1665(payload: &Value) -> InvestorTrend {
    let ob = payload.get("t1665OutBlock");
    let mut rows: Vec<InvestorTrendRow> = payload
        .get("t1665OutBlock1")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|row| InvestorTrendRow {
                    date: text(row, "date"),
                    index_value: num(row, "jisu"),
                    volume: parse_investor_slots(row, "sv"),
                    amount: parse_investor_slots(row, "sa"),
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| a.date.cmp(&b.date));
    InvestorTrend {
        market_code: ob.map(|b| text(b, "mcode")).unwrap_or_default(),
        market_name: ob.map(|b| text(b, "mname")).unwrap_or_default(),
        rows,
    }
}

/// t1602 시간대별투자자매매추이 1행. `time`은 LS 원문 8자리(예: "10263000" —
/// HHMMSS + 2자리)를 정렬/중복제거 키로 그대로 두고, `label`에 차트 x축용
/// HH:MM을 얹는다. 값은 요청한 gubun1(수량/금액) 단위 그대로의 주체별
/// 순매수(OutBlock1 sv_xx — 스펙상 슬롯별 "…순매수" 필드만 존재).
#[derive(Debug, Clone, serde::Serialize)]
pub struct InvestorTimeRow {
    /// LS 원문 시간(HHMMSS00)
    pub time: String,
    /// HH:MM
    pub label: String,
    pub investors: InvestorBreakdown,
}

/// t1602 응답(시간 행 + 당일 누적 스냅샷).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct InvestorTimeTrend {
    /// time 오름차순 정렬
    pub rows: Vec<InvestorTimeRow>,
    /// t1602OutBlock의 svolume_xx(주체별 누적 순매수) 스냅샷
    pub summary: InvestorBreakdown,
    /// 이번 요청이 소비한 연속조회 페이지 수
    pub pages: u32,
    /// 페이지 상한으로 전체 시간 행을 다 못 모았으면 true
    pub truncated: bool,
}

/// t1602 한 페이지 파싱 → (시간 행들, 다음 cts_time).
fn parse_t1602_page(payload: &Value) -> (Vec<InvestorTimeRow>, String) {
    let next_cts = payload
        .get("t1602OutBlock")
        .map(|b| text(b, "cts_time"))
        .unwrap_or_default();
    let rows = payload
        .get("t1602OutBlock1")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    let time = text(row, "time");
                    if time.len() < 4 {
                        return None;
                    }
                    Some(InvestorTimeRow {
                        label: format!("{}:{}", &time[0..2], &time[2..4]),
                        investors: parse_investor_slots(row, "sv"),
                        time,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (rows, next_cts)
}

/// t1514 업종기간별추이 1행(일/주/월): 지수 OHLC + 시장 폭(등락종목수) +
/// 외인/기관 순매수.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexTrendRow {
    /// YYYYMMDD
    pub date: String,
    pub upcode: String,
    /// 지수 (jisu)
    pub index_value: f64,
    pub sign: String,
    pub change: f64,
    /// 등락율 % (diff)
    pub diff_pct: f64,
    /// 시가지수/고가지수/저가지수
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub volume: f64,
    /// 거래증가율 % (diff_vol)
    pub volume_change_pct: f64,
    /// 거래대금1/거래대금2
    pub value: f64,
    pub value2: f64,
    /// 상승/보합/하락 종목수 (high/unchg/low)
    pub advancing: f64,
    pub flat: f64,
    pub declining: f64,
    /// 상한/하한 종목수 (up/down)
    pub limit_up: f64,
    pub limit_down: f64,
    /// 전체 종목수 (totjo)
    pub total_stocks: f64,
    /// 상승종목비율 % (uprate)
    pub advancing_ratio_pct: f64,
    /// 외인순매수/기관순매수 (frgsvolume/orgsvolume)
    pub foreign_net_buy: f64,
    pub institution_net_buy: f64,
    /// 거래비중 % (rate — 요청 rate_gbn 기준)
    pub trade_weight_pct: f64,
    /// 업종배당수익률 % (divrate)
    pub dividend_yield_pct: f64,
}

pub fn parse_t1514_rows(payload: &Value) -> Vec<IndexTrendRow> {
    let Some(rows) = payload.get("t1514OutBlock1").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out: Vec<IndexTrendRow> = rows
        .iter()
        .map(|row| IndexTrendRow {
            date: text(row, "date"),
            upcode: text(row, "upcode"),
            index_value: num(row, "jisu"),
            sign: text(row, "sign"),
            change: num(row, "change"),
            diff_pct: num(row, "diff"),
            open: num(row, "openjisu"),
            high: num(row, "highjisu"),
            low: num(row, "lowjisu"),
            volume: num(row, "volume"),
            volume_change_pct: num(row, "diff_vol"),
            value: num(row, "value1"),
            value2: num(row, "value2"),
            advancing: num(row, "high"),
            flat: num(row, "unchg"),
            declining: num(row, "low"),
            limit_up: num(row, "up"),
            limit_down: num(row, "down"),
            total_stocks: num(row, "totjo"),
            advancing_ratio_pct: num(row, "uprate"),
            foreign_net_buy: num(row, "frgsvolume"),
            institution_net_buy: num(row, "orgsvolume"),
            trade_weight_pct: num(row, "rate"),
            dividend_yield_pct: num(row, "divrate"),
        })
        .collect();
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

/// t1752 상위 회원사 1행.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MemberRow {
    /// 회원사코드 (tradno)
    pub member_code: String,
    /// 회원사명 (tradname)
    pub member_name: String,
    /// 매도/매수/순매수 수량 (tradmdvol/tradmsvol/tradmssvol)
    pub sell_volume: f64,
    pub buy_volume: f64,
    pub net_buy_volume: f64,
    /// 창구거래 (wintrd)
    pub window_trade: f64,
    /// 비중/순비중 % (winrat/swinrat)
    pub weight_pct: f64,
    pub net_weight_pct: f64,
    /// 외국계여부 (wgubun == "1")
    pub is_foreign: bool,
}

/// t1752 응답: 외국계 합계 + 상위 회원사 목록.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct MembersSnapshot {
    /// 외국계매도/외국계매수 합계 (t1752OutBlock fwdvl/fwsvl)
    pub foreign_sell_total: f64,
    pub foreign_buy_total: f64,
    pub members: Vec<MemberRow>,
}

pub fn parse_t1752(payload: &Value) -> MembersSnapshot {
    let ob = payload.get("t1752OutBlock");
    let members = payload
        .get("t1752OutBlock1")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|row| MemberRow {
                    member_code: text(row, "tradno"),
                    member_name: text(row, "tradname"),
                    sell_volume: num(row, "tradmdvol"),
                    buy_volume: num(row, "tradmsvol"),
                    net_buy_volume: num(row, "tradmssvol"),
                    window_trade: num(row, "wintrd"),
                    weight_pct: num(row, "winrat"),
                    net_weight_pct: num(row, "swinrat"),
                    is_foreign: text(row, "wgubun") == "1",
                })
                .collect()
        })
        .unwrap_or_default();
    MembersSnapshot {
        foreign_sell_total: ob.map(|b| num(b, "fwdvl")).unwrap_or(0.0),
        foreign_buy_total: ob.map(|b| num(b, "fwsvl")).unwrap_or(0.0),
        members,
    }
}

/// t8424 업종 목록 1행.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexCategory {
    pub upcode: String,
    /// 업종명 (hname)
    pub name: String,
}

pub fn parse_t8424_rows(payload: &Value) -> Vec<IndexCategory> {
    let Some(rows) = payload.get("t8424OutBlock").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    rows.iter()
        .map(|row| IndexCategory {
            upcode: text(row, "upcode"),
            name: text(row, "hname"),
        })
        .collect()
}

/// t1511 연관지수(첫~네번째 지수) 1행.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RelatedIndex {
    pub code: String,
    pub name: String,
    pub value: f64,
    pub sign: String,
    pub change: f64,
    pub diff_pct: f64,
}

/// t1511 업종현재가 스냅샷.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexQuote {
    /// 요청 upcode 에코 (t1511OutBlock에는 upcode가 없음)
    pub upcode: String,
    /// 업종명 (hname)
    pub name: String,
    /// 현재지수 (pricejisu)
    pub index_value: f64,
    /// 전일지수 (jniljisu)
    pub prev_index: f64,
    pub sign: String,
    pub change: f64,
    /// 지수등락율 % (diffjisu)
    pub diff_pct: f64,
    /// 시/고/저 지수와 시각 (openjisu/opentime …)
    pub open: f64,
    pub open_time: String,
    pub high: f64,
    pub high_time: String,
    pub low: f64,
    pub low_time: String,
    /// 당일/전일 거래량과 대비 (volume/jnilvolume/volumechange/volumerate)
    pub volume: f64,
    pub prev_volume: f64,
    pub volume_change: f64,
    pub volume_rate_pct: f64,
    /// 당일/전일 거래대금과 대비 (value/jnilvalue/valuechange/valuerate)
    pub value: f64,
    pub prev_value: f64,
    pub value_change: f64,
    pub value_rate_pct: f64,
    /// 상승/상한/보합/하락/하한 종목수 (highjo/upjo/unchgjo/lowjo/downjo)
    pub advancing: f64,
    pub limit_up: f64,
    pub flat: f64,
    pub declining: f64,
    pub limit_down: f64,
    /// 52주 최고/최저 (whjisu/whchange/whjday, wljisu/wlchange/wljday)
    pub week52_high: f64,
    pub week52_high_change_pct: f64,
    pub week52_high_date: String,
    pub week52_low: f64,
    pub week52_low_change_pct: f64,
    pub week52_low_date: String,
    /// 연중 최고/최저 (yhjisu/yhchange/yhjday, yljisu/ylchange/yljday)
    pub year_high: f64,
    pub year_high_change_pct: f64,
    pub year_high_date: String,
    pub year_low: f64,
    pub year_low_change_pct: f64,
    pub year_low_date: String,
    /// 첫~네번째 연관지수 (first/second/third/fourth 계열)
    pub related: Vec<RelatedIndex>,
}

pub fn parse_t1511(upcode: &str, payload: &Value) -> Option<IndexQuote> {
    let ob = payload.get("t1511OutBlock")?;
    if !ob.is_object() {
        return None;
    }
    let related = [
        (
            "firstjcode",
            "firstjname",
            "firstjisu",
            "firsign",
            "firchange",
            "firdiff",
        ),
        (
            "secondjcode",
            "secondjname",
            "secondjisu",
            "secsign",
            "secchange",
            "secdiff",
        ),
        (
            "thirdjcode",
            "thirdjname",
            "thirdjisu",
            "thrsign",
            "thrchange",
            "thrdiff",
        ),
        (
            "fourthjcode",
            "fourthjname",
            "fourthjisu",
            "forsign",
            "forchange",
            "fordiff",
        ),
    ]
    .iter()
    .filter_map(|(code, name, jisu, sign, change, diff)| {
        let code = text(ob, code);
        if code.is_empty() {
            return None;
        }
        Some(RelatedIndex {
            code,
            name: text(ob, name),
            value: num(ob, jisu),
            sign: text(ob, sign),
            change: num(ob, change),
            diff_pct: num(ob, diff),
        })
    })
    .collect();
    Some(IndexQuote {
        upcode: upcode.to_string(),
        name: text(ob, "hname"),
        index_value: num(ob, "pricejisu"),
        prev_index: num(ob, "jniljisu"),
        sign: text(ob, "sign"),
        change: num(ob, "change"),
        diff_pct: num(ob, "diffjisu"),
        open: num(ob, "openjisu"),
        open_time: text(ob, "opentime"),
        high: num(ob, "highjisu"),
        high_time: text(ob, "hightime"),
        low: num(ob, "lowjisu"),
        low_time: text(ob, "lowtime"),
        volume: num(ob, "volume"),
        prev_volume: num(ob, "jnilvolume"),
        volume_change: num(ob, "volumechange"),
        volume_rate_pct: num(ob, "volumerate"),
        value: num(ob, "value"),
        prev_value: num(ob, "jnilvalue"),
        value_change: num(ob, "valuechange"),
        value_rate_pct: num(ob, "valuerate"),
        advancing: num(ob, "highjo"),
        limit_up: num(ob, "upjo"),
        flat: num(ob, "unchgjo"),
        declining: num(ob, "lowjo"),
        limit_down: num(ob, "downjo"),
        week52_high: num(ob, "whjisu"),
        week52_high_change_pct: num(ob, "whchange"),
        week52_high_date: text(ob, "whjday"),
        week52_low: num(ob, "wljisu"),
        week52_low_change_pct: num(ob, "wlchange"),
        week52_low_date: text(ob, "wljday"),
        year_high: num(ob, "yhjisu"),
        year_high_change_pct: num(ob, "yhchange"),
        year_high_date: text(ob, "yhjday"),
        year_low: num(ob, "yljisu"),
        year_low_change_pct: num(ob, "ylchange"),
        year_low_date: text(ob, "yljday"),
        related,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn uc2_retry_reenters_physical_budget_and_forwards_one_attempt() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = seen.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(v): axum::Json<Value>| {
            captured.lock().unwrap().push(v.clone());
            async move { axum::Json(json!({"status":503,"headers":{},"payload":{"rsp_cd":"IGW00201"},"attempts":1,"result":"throttle","outcome_unknown":false})) }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = LsAuth::test_fixture_at(&format!("http://{address}"));
        // UC-4: task-scoped burst-2 lane keeps this retry arithmetic independent
        // of the production default (burst 4) and of other tests' consumption.
        let lane = crate::us_chart_lane::test_lane(0.2, 2, std::time::Duration::from_millis(15));
        let result = crate::us_chart_lane::TEST_LANE
            .scope(
                lane,
                crate::us_chart_lane::VALIDATION.scope(
                    true,
                    client.fetch_overseas_minute_chart(
                        "82", "UC2", 1, "20260909", "20260909", 4, None, None,
                    ),
                ),
            )
            .await;
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("chart_validation_budget_exhausted"));
        let calls = seen.lock().unwrap();
        assert_eq!(
            calls.len(),
            2,
            "initial + retry consume burst; the third physical send is refused"
        );
        assert!(calls.iter().all(|v| v["max_physical_attempts"] == 1));
        drop(calls);
        server.abort();
    }
    /// UC-4 모의 coordinator: 페이지 `i`(0부터)는 `pages[i]` 의 (ET 날짜, 끝 라벨 HHMMSS)
    /// 행을 싣고, 마지막 페이지만 `tr_cont=N`. 커서는 페이지 번호를 적는다.
    async fn uc4_paged_mock(
        pages: Vec<Vec<(&'static str, &'static str)>>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = seen.clone();
        let pages = std::sync::Arc::new(pages);
        let app = axum::Router::new().route(
            "/v2/execute",
            axum::routing::post(move |axum::Json(v): axum::Json<Value>| {
                let captured = captured.clone();
                let pages = pages.clone();
                async move {
                    captured.lock().unwrap().push(v.clone());
                    let cursor = v["body"]["g3203InBlock"]["cts_date"].as_str().unwrap_or("").to_string();
                    let index: usize = if cursor.is_empty() { 0 } else { cursor.trim_start_matches('P').parse().unwrap() };
                    let last = index + 1 >= pages.len();
                    let rows: Vec<Value> = pages[index].iter().map(|(date, time)| json!({
                        "date": date, "loctime": time, "open": "10", "high": "11", "low": "9",
                        "close": "10.5", "exevol": "3"
                    })).collect();
                    let next = if last { "99999999".to_string() } else { format!("P{}", index + 1) };
                    axum::Json(json!({
                        "status": 200, "headers": {"tr_cont": if last {"N"} else {"Y"}},
                        "payload": {"rsp_cd": "00000",
                            "g3203OutBlock": {"cts_date": next, "cts_time": if last {"999999"} else {"000000"}},
                            "g3203OutBlock1": rows},
                        "sent_at": "2026-09-27T00:00:00Z", "attempts": 1, "result": "success",
                        "outcome_unknown": false, "error": null
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{address}"), seen, server)
    }

    /// N-1: a 4-page daytime D re-completion (the `us_forming_response` page cap)
    /// finishes inside the production default budget (burst 4); the old burst
    /// 2 refuses the third page.
    #[tokio::test]
    async fn uc4_four_page_daytime_d_recompletion_fits_default_budget() {
        let pages = vec![
            vec![("20260909", "000300"), ("20260909", "000400")],
            vec![("20260908", "230100"), ("20260908", "230200")],
            vec![("20260908", "220100"), ("20260908", "220200")],
            vec![("20260908", "200100"), ("20260908", "200200")],
        ];
        let (base, seen, server) = uc4_paged_mock(pages.clone()).await;
        let client = LsAuth::test_fixture_at(&base);
        let fetch = crate::us_chart_lane::TEST_LANE
            .scope(
                crate::us_chart_lane::default_test_lane(),
                crate::us_chart_lane::VALIDATION.scope(
                    true,
                    client.fetch_overseas_minute_chart(
                        "82", "UC4", 1, "20260908", "20260909", 4, None, None,
                    ),
                ),
            )
            .await
            .expect("4 pages inside burst 4");
        assert_eq!(fetch.pages, 4);
        assert_eq!(fetch.end_signal, Some(EndSignal::TrContN));
        assert!(!fetch.truncated);
        assert_eq!(fetch.candles.len(), 8);
        {
            let calls = seen.lock().unwrap();
            assert_eq!(calls.len(), 4);
            assert!(calls.iter().all(|v| v["max_physical_attempts"] == 1));
        }
        server.abort();

        let (base, seen, server) = uc4_paged_mock(pages).await;
        let client = LsAuth::test_fixture_at(&base);
        let refused = crate::us_chart_lane::TEST_LANE
            .scope(
                crate::us_chart_lane::test_lane(0.2, 2, std::time::Duration::from_millis(15)),
                crate::us_chart_lane::VALIDATION.scope(
                    true,
                    client.fetch_overseas_minute_chart(
                        "82", "UC4", 1, "20260908", "20260909", 4, None, None,
                    ),
                ),
            )
            .await;
        assert!(refused
            .unwrap_err()
            .to_string()
            .contains("chart_validation_budget_exhausted"));
        assert_eq!(seen.lock().unwrap().len(), 2);
        server.abort();
    }

    /// UC-4 tail: pages are newest-first; 500 rows are not 500 minutes, so the
    /// walk continues while the provider says more remain and stops only when a
    /// row whose INTERVAL START is before the prior boundary appears.
    #[tokio::test]
    async fn uc4_tail_follows_continuation_until_prior_boundary() {
        // Prior boundary 09:31:00 ET (start label). Page 1 ends at start 09:40;
        // page 2 carries start 09:30 (< boundary) -> connected; page 3 unused.
        let since = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260909", "093100");
        let pages = vec![
            vec![("20260909", "094100"), ("20260909", "094200")],
            vec![("20260909", "093100"), ("20260909", "093200")],
            vec![("20260909", "092100")],
        ];
        let (base, seen, server) = uc4_paged_mock(pages.clone()).await;
        let client = LsAuth::test_fixture_at(&base);
        let tail = client
            .fetch_overseas_minute_tail("82", "UC4", "20260902", "20260909", since, 4)
            .await
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().len(),
            2,
            "continued once, stopped at boundary"
        );
        assert!(tail.reached_floor && !tail.truncated && tail.end_signal.is_none());
        assert_eq!(tail.candles.iter().map(|c| c.ts).min(), Some(since - 60));
        server.abort();

        // Same listing with a one-page cap: continuation remains but the cap
        // ends the walk before the boundary -> not connected (truncated).
        let (base, seen, server) = uc4_paged_mock(pages).await;
        let client = LsAuth::test_fixture_at(&base);
        let short = client
            .fetch_overseas_minute_tail("82", "UC4", "20260902", "20260909", since, 1)
            .await
            .unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(!short.reached_floor && short.truncated);
        server.abort();

        // A row ending exactly at the boundary starts one minute before it.
        let edge = vec![vec![("20260909", "093100")]];
        let (base, _seen, server) = uc4_paged_mock(edge).await;
        let client = LsAuth::test_fixture_at(&base);
        let edge = client
            .fetch_overseas_minute_tail("82", "UC4", "20260902", "20260909", since, 4)
            .await
            .unwrap();
        assert!(edge.reached_floor);
        server.abort();
    }

    #[test]
    fn uc2_parser_records_bad_schema_timestamp_and_numeric_rows() {
        for payload in [
            json!({}),
            json!({"g3203OutBlock1":{}}),
            json!({"g3203OutBlock1":[{"date":"bad","loctime":"040100"}]}),
            json!({"g3203OutBlock1":[{"date":"20260909","loctime":"040100","open":"x","high":"1","low":"1","close":"1","exevol":"2"}]}),
        ] {
            assert!(g3203_parse_errors(&payload, &parse_g3203_candles(&payload)) > 0);
        }
        let good = json!({"g3203OutBlock1":[{"date":"20260909","loctime":"040100","open":"1","high":"1","low":"1","close":"1","exevol":"0"}]});
        assert_eq!(g3203_parse_errors(&good, &parse_g3203_candles(&good)), 0);
    }

    #[test]
    fn t3320_request_uses_official_six_digit_gicode() {
        assert_eq!(domestic_financial_gicode("005930"), "005930");
        assert_eq!(domestic_financial_gicode(" A005930 "), "005930");
    }

    #[test]
    fn retry_delay_is_exponential_jittered_and_bounded() {
        let delays: Vec<u128> = (1..=8)
            .map(|attempt| ls_retry_delay(attempt).as_millis())
            .collect();
        assert!(delays[1] > delays[0]);
        assert!(delays[2] > delays[1]);
        assert!(delays.iter().all(|delay| *delay <= 5_500));
        assert_ne!(delays[0] * 2, delays[1]);
    }

    #[tokio::test]
    async fn n7s9_physical_cap_binds_all_t8451_pages_and_internal_retries() {
        let caps = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let handler_caps = caps.clone();
        let handler_calls = calls.clone();
        let app = axum::Router::new().route(
            "/v2/execute",
            axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
                let handler_caps = handler_caps.clone();
                let handler_calls = handler_calls.clone();
                async move {
                    let call = handler_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let cap = request["max_physical_attempts"].as_u64().unwrap() as u8;
                    handler_caps.lock().unwrap().push(cap);
                    let attempts = u32::from(cap.min(3));
                    let throttled = call == 2;
                    let next = match call { 0 => "20260902", 1 => "20260901", _ => "20260831" };
                    axum::Json(json!({
                        "request_id":request["request_id"], "tr":"t8451",
                        "status":if throttled {503}else{200}, "headers":{},
                        "payload":if throttled {
                            json!({"rsp_cd":"IGW00201","rsp_msg":"거래건수를 초과"})
                        } else {
                            json!({"rsp_cd":"00000","t8451OutBlock":{"cts_date":next},
                                "t8451OutBlock1":[{"date":"20260903","open":"1","high":"1","low":"1","close":"1","jdiff_vol":"1"}]})
                        },
                        "sent_at":"2026-09-21T00:00:00Z", "attempts":attempts,
                        "result":if throttled {"retryable"}else{"success"},
                        "outcome_unknown":false, "error":null
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = LsAuth::test_fixture_at(&format!("http://{address}"));
        let error = client
            .fetch_daily_chart_for_update_capped("005930", "D", "20260901", "20260903", "K", 8)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("rate-limited persistently"));
        assert_eq!(*caps.lock().unwrap(), [8, 5, 2]);
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            3,
            "8 reserved sends must not become 8 pages x 3 sends"
        );
        server.abort();
    }
    use serde_json::json;

    #[test]
    fn o3101_paged_fixture_merges_cme_products_after_hkex_first_page() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/o3101-paged-master.json"))
                .expect("valid o3101 fixture");
        let fixture_pages = fixture.as_array().expect("fixture page array");
        let first_rows = fixture_pages[0]["payload"]["o3101OutBlock"]
            .as_array()
            .expect("first-page rows");
        assert!(
            first_rows.iter().all(|row| text(row, "ExchCd") != "CME"),
            "the regression fixture must prove that a single HKEX page misses CME"
        );

        let mut acc = OverseasFutureMasterAccumulator::default();
        for (page_index, fixture_page) in fixture_pages.iter().enumerate() {
            let expected_request_key = match page_index {
                0 => "",
                1 => "o3101-page-2",
                2 => "o3101-page-3",
                _ => unreachable!("bounded fixture"),
            };
            assert_eq!(acc.continuation_key, expected_request_key);
            let page = OverseasPage {
                payload: fixture_page["payload"].clone(),
                tr_cont: fixture_page["tr_cont"]
                    .as_str()
                    .expect("tr_cont string")
                    .to_string(),
                tr_cont_key: fixture_page["tr_cont_key"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                http_status: 200,
                response_at: String::new(),
                attempts: 1,
                raw_response: fixture_page["payload"].to_string(),
            };
            if !acc.absorb(page).expect("merge o3101 page") {
                break;
            }
        }
        let master = acc.finish();
        let rows = master.payload["o3101OutBlock"]
            .as_array()
            .expect("merged master rows");

        assert_eq!(master.pages, 3);
        assert_eq!(rows.len(), 5);
        for product in ["NQ", "ES"] {
            assert!(rows
                .iter()
                .any(|row| { text(row, "ExchCd") == "CME" && text(row, "BscGdsCd") == product }));
        }
    }

    #[test]
    fn o3101_continuation_requires_the_broker_response_key() {
        let mut acc = OverseasFutureMasterAccumulator::default();
        let error = acc
            .absorb(OverseasPage {
                payload: json!({"rsp_cd": "00000", "o3101OutBlock": []}),
                tr_cont: "Y".to_string(),
                tr_cont_key: String::new(),
                http_status: 200,
                response_at: String::new(),
                attempts: 1,
                raw_response: "{}".to_string(),
            })
            .expect_err("tr_cont=Y without a response key must fail");

        assert!(error.to_string().contains("required tr_cont_key"));
    }

    #[test]
    fn o3101_page_cap_rejects_a_continued_partial_master() {
        let mut acc = OverseasFutureMasterAccumulator::default();
        for page_index in 0..OVERSEAS_FUTURE_MASTER_MAX_PAGES {
            let result = acc.absorb(OverseasPage {
                payload: json!({
                    "rsp_cd": "00000",
                    "o3101OutBlock": [{
                        "Symbol": format!("TEST{page_index}"),
                        "BscGdsCd": "TEST",
                        "ExchCd": "TEST",
                    }],
                }),
                tr_cont: "Y".to_string(),
                tr_cont_key: format!("next-{page_index}"),
                http_status: 200,
                response_at: String::new(),
                attempts: 1,
                raw_response: "{}".to_string(),
            });
            if page_index + 1 == OVERSEAS_FUTURE_MASTER_MAX_PAGES {
                assert!(result
                    .expect_err("continued page at cap must fail")
                    .to_string()
                    .contains("refusing partial master"));
            } else {
                assert!(result.expect("page below cap"));
            }
        }
    }

    /// 레그 계량기는 **future 가 죽어도 남는 외부 카운터**여야 한다 — 그래야
    /// 호출부가 Err/취소 경로에서도 예산을 차감할 수 있다(그 차감이 빠져 있어서
    /// `max_calls` 가 런 상한 노릇을 못 했다).
    ///
    /// 되돌리기 검증: `guard_reserve_call` 의 계량/상한 중 하나를 지우면 실패한다.
    #[test]
    fn walk_guard_counts_and_hard_caps_gate_calls_outside_the_future() {
        let meter = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let g = OverseasWalkGuard {
            deadline: None,
            calls: Some(meter.clone()),
            max_calls: Some(4),
        };
        // walk 이 페이지마다 부르는 그 지점. throttle 재시도도 같은 슬롯을 쓴다.
        for _ in 0..3 {
            assert!(guard_reserve_call(Some(&g)));
        }
        assert!(guard_reserve_call(Some(&g)));
        assert_eq!(meter.load(std::sync::atomic::Ordering::Relaxed), 4);
        assert!(
            !guard_reserve_call(Some(&g)),
            "성공 페이지가 아니라 실제 요청 수 4에서 hard cap이어야 한다"
        );
        assert_eq!(meter.load(std::sync::atomic::Ordering::Relaxed), 4);
        // guard 없는 호출자(읽기 경로)는 아무 일도 하지 않는다.
        assert!(guard_reserve_call(None));
        assert!(!guard_expired(None), "상한 없는 호출자는 만료되지 않는다");
        // 이미 지난 상한은 즉시 만료 — walk 이 첫 페이지도 시작하지 않는다.
        let past = OverseasWalkGuard {
            deadline: Some(std::time::Instant::now() - std::time::Duration::from_secs(1)),
            calls: None,
            max_calls: None,
        };
        assert!(guard_expired(Some(&past)));
        assert!(!guard_reserve_call(Some(&past)));
        // 상한만 있고 계량기가 없으면 검증 불가능하므로 fail-closed한다.
        let unmetered_cap = OverseasWalkGuard {
            deadline: None,
            calls: None,
            max_calls: Some(1),
        };
        assert!(!guard_reserve_call(Some(&unmetered_cap)));
    }

    #[test]
    fn period_gubun_maps_dwmy() {
        assert_eq!(ls_period_gubun("D"), "2");
        assert_eq!(ls_period_gubun("W"), "3");
        assert_eq!(ls_period_gubun("M"), "4");
        assert_eq!(ls_period_gubun("Y"), "5");
        assert_eq!(ls_period_gubun("x"), "2");
    }

    #[test]
    fn parses_t8451_rows_to_candles() {
        // Shape mirrors the live probe (2026-07-01, 통합차트 exchgubun).
        let payload = json!({
            "t8451OutBlock": { "cts_date": "" },
            "t8451OutBlock1": [
                { "date": "20260625", "open": 359500, "high": 362500, "low": 352000,
                  "close": 358500, "jdiff_vol": 36157158, "value": 12953176 },
                { "date": "20260626", "open": 354000, "high": 355000, "low": 350000,
                  "close": 352000, "jdiff_vol": 20000000, "value": 7000000 }
            ]
        });
        let candles = parse_t8451_candles(&payload);
        assert_eq!(candles.len(), 2);
        assert_eq!(candles[0].close, 358500.0);
        assert_eq!(candles[0].volume, 36157158.0);
        assert_eq!(candles[0].ts, parse_yyyymmdd("20260625"));
        assert!(candles[1].ts > candles[0].ts);
    }

    #[test]
    fn parses_t8451_n18_a1f_session_metadata_without_changing_candles() {
        let payload = json!({
            "t8451OutBlock": {
                "krx_fm_s_time": "000000",
                "krx_fm_e_time": "  ",
                "krx_fm_dshmin": "07",
                "krx_am_s_time": "160000",
                "krx_am_e_time": "246000",
                "krx_am_dshmin": 3
            },
            "t8451OutBlock1": [{
                "date": "20260919", "open": 10, "high": 12, "low": 9,
                "close": 11, "jdiff_vol": 7
            }]
        });
        let metadata = parse_t8451_session_metadata(&payload);
        assert!(metadata.header_present);
        assert_eq!(metadata.krx_fm_s_time.state, T8451MetadataState::Zero);
        assert_eq!(metadata.krx_fm_e_time.state, T8451MetadataState::Blank);
        assert_eq!(metadata.krx_fm_dshmin.state, T8451MetadataState::Valid);
        assert_eq!(metadata.krx_am_s_time.state, T8451MetadataState::Valid);
        assert_eq!(metadata.krx_am_e_time.state, T8451MetadataState::Invalid);
        assert_eq!(metadata.krx_am_dshmin.state, T8451MetadataState::Invalid);
        assert_eq!(metadata.krx_am_dshmin.raw.as_deref(), Some("3"));
        assert_eq!(parse_t8451_candles(&payload).len(), 1);
    }

    #[test]
    fn parses_t8451_n18_a1f_missing_fields_and_rejects_other_tr_headers() {
        let partial = parse_t8451_session_metadata(&json!({
            "t8451OutBlock": {"krx_am_dshmin": "00"}
        }));
        assert!(partial.header_present);
        assert_eq!(partial.krx_am_dshmin.state, T8451MetadataState::Zero);
        assert_eq!(partial.krx_am_s_time.state, T8451MetadataState::Missing);

        let other = parse_t8451_session_metadata(&json!({
            "t8452OutBlock": {"krx_am_s_time": "160000"}
        }));
        assert!(!other.header_present);
        assert_eq!(other.krx_am_s_time.state, T8451MetadataState::Missing);
    }

    #[test]
    fn parses_t8429_daily_index_fixture_with_utc_midnight_dates() {
        let payload = json!({
            "t8429OutBlock": { "cts_date": "20260624" },
            "t8429OutBlock1": [
                { "date": "20260625", "open": "2600.1", "high": "2620.2",
                  "low": "2590.3", "close": "2610.4", "jdiff_vol": "12345" }
            ]
        });
        let candles = parse_ls_daily_candles(&payload, "t8429OutBlock1");
        assert_eq!(candles.len(), 1);
        assert_eq!(candles[0].ts, parse_yyyymmdd("20260625"));
        assert_eq!(candles[0].close, 2610.4);
    }

    #[test]
    fn parses_t3518_daily_and_intraday_with_explicit_et_conversion() {
        let payload = json!({
            "t3518OutBlock": { "cts_date": "20260306", "cts_time": "093000" },
            "t3518OutBlock1": [
                { "date": "20260309", "time": "09300000", "open": "100.0000",
                  "high": "102.0000", "low": "99.0000", "price": "101.5000", "volume": "7" }
            ]
        });
        let daily = parse_t3518_candles(&payload, "1d");
        assert_eq!(daily[0].ts, parse_yyyymmdd("20260309"));
        let minute = parse_t3518_candles(&payload, "1m");
        assert_eq!(
            minute[0].ts,
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260309", "093000")
        );
        assert_eq!(minute[0].close, 10_150.0);
        assert_eq!(minute[0].open, 10_000.0);
        assert_eq!(minute[0].volume, 7.0);
    }

    #[test]
    fn t3518_kind_s_official_example_restores_two_decimal_index_units() {
        // docs/broker-apis/ls-sec-openapi-tr-field-spec.json t3518 official
        // example: NASDAQ 13,240.77 is encoded on the wire as 132.4077.
        let payload = json!({
            "t3518OutBlock1": [{
                "date": "20230602", "time": "16155900",
                "open": "131.9048", "high": "132.5621",
                "low": "131.2586", "price": "132.4077",
                "volume": "000000000000"
            }]
        });
        let candle = parse_t3518_candles(&payload, "D")[0];
        assert_eq!(candle.open, 13_190.48);
        assert_eq!(candle.high, 13_256.21);
        assert_eq!(candle.low, 13_125.86);
        assert_eq!(candle.close, 13_240.77);
        assert_eq!(candle.volume, 0.0);
    }

    #[test]
    fn parses_t8452_minute_rows_with_datetime_ts() {
        // Shape mirrors the live probe (2026-07-01, 통합 15분봉, time=HHMMSS).
        let payload = json!({
            "t8452OutBlock": { "cts_date": "", "cts_time": "" },
            "t8452OutBlock1": [
                { "date": "20260630", "time": "143000", "open": 340250, "high": 340500,
                  "low": 337500, "close": 338000, "jdiff_vol": 808132 },
                { "date": "20260630", "time": "150000", "open": 337500, "high": 337750,
                  "low": 337000, "close": 337250, "jdiff_vol": 675036 }
            ]
        });
        let candles = parse_t8452_candles(&payload);
        assert_eq!(candles.len(), 2);
        assert_eq!(candles[0].close, 338000.0);
        // ts encodes date+time (14:30 < 15:00 same day) and exceeds the day's midnight.
        assert!(candles[1].ts > candles[0].ts);
        assert_eq!(candles[1].ts - candles[0].ts, 30 * 60); // 14:30 -> 15:00 = 30 min
        assert!(candles[0].ts > parse_yyyymmdd("20260630"));
        assert_eq!(candles[0].ts, parse_yyyymmdd_hhmmss("20260630", "143000"));
    }

    #[test]
    fn parses_t1702_investor_flow_rows() {
        // Shape mirrors the spec resExample (t1702, 2025-08-05).
        let payload = json!({
            "t1702OutBlock1": [
                { "date": "20250805", "close": 3280, "sign": "2", "change": 60,
                  "diff": "1.86", "volume": 887335,
                  "tjj0000": -1, "tjj0001": 83, "tjj0002": 0, "tjj0003": 0,
                  "tjj0004": 0, "tjj0005": 0, "tjj0006": 89, "tjj0007": -4,
                  "tjj0008": -554, "tjj0009": 385, "tjj0010": 1, "tjj0011": 0,
                  "tjj0018": 171, "tjj0016": 387, "tjj0017": -4, "value": 2922 }
            ],
            "rsp_cd": "00000"
        });
        let rows = parse_t1702_rows(&payload);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.date, "20250805");
        assert_eq!(r.close, 3280.0);
        assert_eq!(r.diff_pct, 1.86);
        assert_eq!(r.investors.securities, 83.0);
        assert_eq!(r.investors.individual, -554.0);
        assert_eq!(r.investors.foreign_total, 387.0);
        assert_eq!(r.investors.institution_total, 171.0);
        // 스펙 amt0017 대신 예시 tjj0017로 와도 기타계가 잡힌다.
        assert_eq!(r.investors.other_total, -4.0);
    }

    #[test]
    fn parses_t1665_investor_trend_sorted_ascending() {
        // Shape mirrors the spec resExample (t1665, newest-first from LS).
        let payload = json!({
            "t1665OutBlock": { "mcode": "001KGG01", "mname": "종       합" },
            "t1665OutBlock1": [
                { "date": "20230619", "jisu": "252618.00", "sv_08": 0, "sa_08": "1",
                  "sv_17": 2, "sa_17": "1", "sv_18": -2, "sa_18": "-3",
                  "sv_99": 0, "sa_99": "2" },
                { "date": "20230616", "jisu": "262579.00", "sv_08": 238, "sa_08": "139",
                  "sv_17": 3, "sa_17": "2", "sv_18": -243, "sa_18": "-142",
                  "sv_99": 2, "sa_99": "1" }
            ],
            "rsp_cd": "00000"
        });
        let trend = parse_t1665(&payload);
        assert_eq!(trend.market_code, "001KGG01");
        assert_eq!(trend.rows.len(), 2);
        // Ascending by date regardless of LS's newest-first order.
        assert_eq!(trend.rows[0].date, "20230616");
        assert_eq!(trend.rows[0].volume.individual, 238.0);
        assert_eq!(trend.rows[0].amount.individual, 139.0);
        assert_eq!(trend.rows[0].amount.institution_total, -142.0);
        assert_eq!(trend.rows[1].index_value, 252618.0);
        assert_eq!(trend.rows[1].volume.foreign_total, 2.0);
    }

    #[test]
    fn parses_t1514_index_trend_rows() {
        // Shape mirrors the spec resExample (t1514, 2023-06-05).
        let payload = json!({
            "t1514OutBlock": { "cts_date": "20230605" },
            "t1514OutBlock1": [
                { "date": "20230605", "jisu": "2610.62", "sign": "2", "change": "9.26",
                  "diff": "0.36", "volume": 263165, "diff_vol": "46.20",
                  "value1": 3884240, "value2": 3884240, "high": 606, "unchg": 91,
                  "low": 253, "up": 0, "down": 0, "totjo": 950, "uprate": "63.79",
                  "frgsvolume": 351, "orgsvolume": 1210, "openjisu": "2617.43",
                  "highjisu": "2617.58", "lowjisu": "2610.40", "upcode": "001",
                  "rate": "0.00", "divrate": "0.00" }
            ],
            "rsp_cd": "00000"
        });
        let rows = parse_t1514_rows(&payload);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.index_value, 2610.62);
        assert_eq!(r.open, 2617.43);
        assert_eq!(r.advancing, 606.0);
        assert_eq!(r.declining, 253.0);
        assert_eq!(r.total_stocks, 950.0);
        assert_eq!(r.foreign_net_buy, 351.0);
        assert_eq!(r.institution_net_buy, 1210.0);
    }

    #[test]
    fn parses_t1752_members_snapshot() {
        // Shape mirrors the spec resExample (t1752, 005930).
        let payload = json!({
            "t1752OutBlock": { "cts_idx": 40, "fwdvl": 65771261, "fwsvl": 94034201 },
            "t1752OutBlock1": [
                { "tradno": "033", "tradname": "JP모간", "wgubun": "1",
                  "tradmdvol": 10485472, "tradmsvol": 18297639, "tradmssvol": 7812167,
                  "wintrd": 28783111, "winrat": "51.0", "swinrat": "27.0" },
                { "tradno": "021", "tradname": "한화투자", "wgubun": "0",
                  "tradmdvol": 10025294, "tradmsvol": 9401013, "tradmssvol": -624281,
                  "wintrd": 19426307, "winrat": "34.0", "swinrat": "-2.0" }
            ],
            "rsp_cd": "00000"
        });
        let snapshot = parse_t1752(&payload);
        assert_eq!(snapshot.foreign_sell_total, 65771261.0);
        assert_eq!(snapshot.foreign_buy_total, 94034201.0);
        assert_eq!(snapshot.members.len(), 2);
        assert!(snapshot.members[0].is_foreign);
        assert_eq!(snapshot.members[0].member_name, "JP모간");
        assert_eq!(snapshot.members[0].net_buy_volume, 7812167.0);
        assert!(!snapshot.members[1].is_foreign);
        assert_eq!(snapshot.members[1].net_weight_pct, -2.0);
    }

    #[test]
    fn parses_t8424_index_categories() {
        let payload = json!({
            "t8424OutBlock": [
                { "upcode": "001", "hname": "종       합" },
                { "upcode": "301", "hname": "코스닥종합" }
            ],
            "rsp_cd": "00000"
        });
        let categories = parse_t8424_rows(&payload);
        assert_eq!(categories.len(), 2);
        assert_eq!(categories[0].upcode, "001");
        assert_eq!(categories[1].name, "코스닥종합");
    }

    #[test]
    fn parses_t1511_index_quote_with_related() {
        // Shape mirrors the spec resExample (t1511, upcode 001). Raw string parse:
        // the object is wide enough to hit serde_json's json! recursion limit.
        let payload: Value = serde_json::from_str(
            r#"{
            "t1511OutBlock": {
                "hname": "종       합", "pricejisu": "2610.62", "jniljisu": "2601.36",
                "sign": "2", "change": "9.26", "diffjisu": "0.36",
                "openjisu": "2617.43", "opentime": "090030",
                "highjisu": "2617.58", "hightime": "090040",
                "lowjisu": "2610.40", "lowtime": "090740",
                "volume": 263165, "jnilvolume": 569620, "volumechange": -306455,
                "volumerate": "46.20", "value": 3884240, "jnilvalue": 9383535,
                "valuechange": -5499295, "valuerate": "41.39",
                "highjo": 606, "upjo": 0, "unchgjo": 91, "lowjo": 253, "downjo": 0,
                "whjisu": "2662.04", "whchange": "-1.93", "whjday": "20220607",
                "wljisu": "2134.77", "wlchange": "22.29", "wljday": "20220930",
                "yhjisu": "2601.38", "yhchange": "0.36", "yhjday": "20230602",
                "yljisu": "2180.67", "ylchange": "19.72", "yljday": "20230103",
                "firstjcode": "001", "firstjname": "종       합",
                "firstjisu": "2610.62", "firsign": "2", "firchange": "9.26",
                "firdiff": "0.03",
                "secondjcode": "002", "secondjname": "대   형  주",
                "secondjisu": "2611.97", "secsign": "2", "secchange": "7.26",
                "secdiff": "0.28"
            },
            "rsp_cd": "00000"
        }"#,
        )
        .expect("payload json");
        let quote = parse_t1511("001", &payload).expect("quote");
        assert_eq!(quote.upcode, "001");
        assert_eq!(quote.index_value, 2610.62);
        assert_eq!(quote.prev_index, 2601.36);
        assert_eq!(quote.advancing, 606.0);
        assert_eq!(quote.declining, 253.0);
        assert_eq!(quote.week52_high, 2662.04);
        assert_eq!(quote.year_low_date, "20230103");
        assert_eq!(quote.related.len(), 2);
        assert_eq!(quote.related[1].code, "002");
        assert_eq!(quote.related[1].value, 2611.97);
    }

    #[test]
    fn token_invalid_is_classified_apart_from_throttle() {
        // 2026-08-03 09:02~09:15 KST 정규장 실측 본문 — 코어엔진이 08-02 저녁에
        // 받은 토큰을 계속 쓰다가 LS가 거부했고, 이게 throttle 로 분류되는 바람에
        // t1602 폴백이 장중 내내 502(요청당 6회 재시도, 10~14초)로 죽었다.
        let rejected = r#"{"rsp_cd":"IGW00121","rsp_msg":"유효하지 않은 token 입니다."}"#;
        assert!(ls_token_invalid(rejected));

        // throttle(IGW00201)/자료없음(IGW40011)/정상은 인증 실패가 아니다 —
        // 여기서 true 가 되면 멀쩡한 토큰을 버리고 재발급을 때린다(초당1 예산 낭비).
        assert!(!ls_token_invalid(
            r#"{"rsp_cd":"IGW00201","rsp_msg":"거래건수를 초과하였습니다."}"#
        ));
        assert!(!ls_token_invalid(
            r#"{"rsp_cd":"IGW40011","rsp_msg":"조회할 자료가 없습니다."}"#
        ));
        assert!(!ls_token_invalid(
            r#"{"t1602OutBlock":{},"rsp_cd":"00000"}"#
        ));
        // 네트워크 오류로 본문이 비면 인증 실패로 오인하지 않는다(throttle 경로 유지).
        assert!(!ls_token_invalid(""));
    }

    #[test]
    fn t1511_missing_outblock_yields_none() {
        assert!(parse_t1511("001", &json!({ "rsp_cd": "00000" })).is_none());
        assert!(parse_t1511("001", &Value::Null).is_none());
    }

    /// **A2 회귀 고정: 0행 페이지의 rsp_cd 판정.** 확정 빈은 정상(00000)과
    /// 자료없음(IGW40011)뿐이고, 그 밖의 0행 — 비정상 rsp_cd, 파싱 불가 200 본문
    /// (rsp_cd="") — 은 실패로 승격해야 한다. 이게 무너지면 장애가 "그 축엔 자료가
    /// 없습니다"(axis_empty)로 나가 프론트가 폴백을 멈춘다(규칙 12/13 위반).
    #[test]
    fn zero_row_pages_are_genuine_empty_only_on_normal_rsp_cd() {
        assert!(zero_row_page_is_genuine_empty("00000"));
        assert!(zero_row_page_is_genuine_empty("IGW40011"));
        // 스로틀/토큰 거부/알 수 없는 코드/빈 본문은 확정 빈이 아니다.
        assert!(!zero_row_page_is_genuine_empty("IGW00201"));
        assert!(!zero_row_page_is_genuine_empty("IGW00121"));
        assert!(!zero_row_page_is_genuine_empty("XX999"));
        assert!(!zero_row_page_is_genuine_empty(""));
    }

    // ----- 해외(미장) 차트 g3203 / g3204 -----------------------------------

    /// g3203 분봉: 현지 `date`+`loctime` 원문이 보존되고, `ts` 는 ET → 절대 epoch
    /// 로 환산되며, 세션 라벨이 현지 시각으로 붙는다.
    #[test]
    fn parses_g3203_rows_preserving_local_wall_clock() {
        let payload = json!({
            "g3203OutBlock": { "s_time": "093000", "e_time": "160000", "timediff": "-13" },
            "g3203OutBlock1": [
                { "date": "20260807", "loctime": "061500", "open": "100.5", "high": "101",
                  "low": "100", "close": "100.8", "exevol": "1200", "amount": "120960" },
                { "date": "20260807", "loctime": "093000", "open": "101", "high": "102",
                  "low": "100.9", "close": "101.7", "exevol": "50000", "amount": "5085000" },
                { "date": "20260807", "loctime": "171500", "open": "101.7", "high": "101.9",
                  "low": "101.5", "close": "101.6", "exevol": "800", "amount": "81280" }
            ]
        });
        let rows = parse_g3203_candles(&payload);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].local_date, "20260807");
        assert_eq!(rows[0].local_time, "061500");
        // 세션 코드는 계약본 값이다(`pre` 가 아니라 `premarket`).
        assert_eq!(rows[0].session, Some("premarket"));
        assert_eq!(rows[1].session, Some("regular"));
        assert_eq!(rows[2].session, Some("after"));
        // 2026-08-07(금) 장중 봉이므로 거래일은 그 날 그대로다.
        assert!(rows.iter().all(|r| r.trading_date == "2026-08-07"));
        // 09:30 EDT = 13:30 UTC.
        assert_eq!(
            rows[1].ts,
            chrono::NaiveDate::from_ymd_opt(2026, 8, 7)
                .unwrap()
                .and_hms_opt(13, 30, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        );
        // 거래량은 `exevol` 이다 — 국장 파서의 `jdiff_vol` 을 쓰면 전 행이 0 이 된다.
        assert_eq!(rows[1].volume, 50000.0);
        assert_eq!(rows[1].amount, 5085000.0);
        assert_eq!(rows[1].close, 101.7);
    }

    /// 국장 분봉 파서를 해외 페이로드에 잘못 쓰면 값이 사라진다는 것을 고정한다
    /// (필드명이 다르다는 사실을 테스트로 못 박아 재사용 유혹을 끊는다).
    #[test]
    fn domestic_minute_parser_cannot_read_overseas_rows() {
        let payload = json!({
            "t8452OutBlock1": [
                { "date": "20260807", "loctime": "093000", "open": 1, "high": 1,
                  "low": 1, "close": 1, "exevol": 999 }
            ]
        });
        let rows = parse_t8452_candles(&payload);
        // `time` 이 없으니 시각은 00:00 으로, `jdiff_vol` 이 없으니 거래량은 0 으로
        // 떨어진다 — 조용한 오염이라 반드시 별도 파서를 써야 한다.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].volume, 0.0);
    }

    /// g3204 일봉: 시각이 없으므로 세션 라벨을 붙이지 않고, ts 는 그 날짜의 UTC
    /// 자정(국장 일봉과 같은 규약)이다.
    #[test]
    fn parses_g3204_daily_rows_without_inventing_sessions() {
        let payload = json!({
            "g3204OutBlock": { "s_time": "093000", "e_time": "160000" },
            "g3204OutBlock1": [
                { "date": "20260806", "open": "99", "high": "101", "low": "98",
                  "close": "100", "volume": "1000000", "amount": "99500000" },
                { "date": "20260807", "open": "100", "high": "103", "low": "99.5",
                  "close": "102", "volume": "1200000", "amount": "122400000" }
            ]
        });
        let rows = parse_g3204_candles(&payload);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.session.is_none()));
        assert!(rows.iter().all(|r| r.local_time.is_empty()));
        assert_eq!(
            rows[1].ts,
            chrono::NaiveDate::from_ymd_opt(2026, 8, 7)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        );
        assert_eq!(rows[1].volume, 1200000.0);
        assert_eq!(rows[1].local_date, "20260807");
    }

    /// 블록이 없거나 날짜가 깨진 행은 조용히 0-ts 봉으로 새어 나가지 않는다.
    #[test]
    fn overseas_parsers_drop_unusable_rows_instead_of_zero_stamping() {
        assert!(parse_g3203_candles(&json!({ "rsp_cd": "00000" })).is_empty());
        assert!(parse_g3204_candles(&Value::Null).is_empty());
        let broken = json!({
            "g3203OutBlock1": [
                { "date": "", "loctime": "093000", "close": 1 },
                { "date": "2026080", "loctime": "093000", "close": 1 },
                { "date": "20260807", "loctime": "093000", "close": 1 }
            ]
        });
        let rows = parse_g3203_candles(&broken);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].ts > 0);
    }

    /// **페치 경계의 라벨 규약 계약** — 파서는 끝, `fetch_*` 출력은 시작이다.
    ///
    /// 이 두 문장을 한 테스트에 함께 못 박는 이유: 둘 중 하나만 지키면 조용한 사고가
    /// 난다. 파서까지 보정하면 이중 보정(-2주기), 페치가 보정을 안 하면
    /// `fetch_overseas_minute_chart` 를 직접 부르는 캔들 스토어 라이터가 LS 원문 끝
    /// 라벨을 저장해 화면과 한 주기 어긋난 시계열이 쌓인다. 실측 근거는
    /// 2026-08-07 AAPL — 정규장 개장 물량 56,235주가 원문에서는 `093100` 봉이고
    /// 실제로는 `[09:30, 09:31)` 이다.
    #[test]
    fn fetch_boundary_emits_interval_start_while_the_parser_stays_interval_end() {
        let payload = json!({
            "g3203OutBlock1": [
                { "date": "20260807", "loctime": "093000", "open": 311.65, "high": 311.72,
                  "low": 311.49, "close": 311.55, "exevol": 944, "amount": 0 },
                { "date": "20260807", "loctime": "093100", "open": 311.37, "high": 313.42,
                  "low": 311.135, "close": 312.7, "exevol": 56235, "amount": 0 },
                { "date": "20260807", "loctime": "160000", "open": 313.67, "high": 313.76,
                  "low": 313.33, "close": 313.37, "exevol": 74588, "amount": 0 }
            ]
        });
        // 1) 파서는 원문 그대로 — 개장 물량이 09:31, 종가 크로스가 16:00 이다.
        let raw = parse_g3203_candles(&payload);
        let raw_open = raw.iter().find(|c| c.volume == 56235.0).expect("개장 물량");
        assert_eq!(
            raw_open.local_time, "093100",
            "파서는 구간 끝 라벨을 유지한다"
        );
        let raw_close = raw
            .iter()
            .find(|c| c.volume == 74588.0)
            .expect("종가 크로스");
        assert_eq!(raw_close.local_time, "160000");
        assert_eq!(
            raw_close.session,
            Some("after"),
            "끝 라벨로는 애프터로 밀린다"
        );

        // 2) 페치 경계(`finish_minute`)를 지나면 구간 시작 라벨이다.
        let mut acc = OverseasChartFetch::new("g3203");
        acc.candles = parse_g3203_candles(&payload);
        acc.finish_minute(1);
        let open = acc.candles.iter().find(|c| c.volume == 56235.0).unwrap();
        assert_eq!(open.local_time, "093000", "개장 물량은 정규장 첫 봉이다");
        assert_eq!(open.session, Some("regular"));
        let close = acc.candles.iter().find(|c| c.volume == 74588.0).unwrap();
        assert_eq!(
            close.local_time, "155900",
            "종가 크로스는 정규장 마지막 봉이다"
        );
        assert_eq!(close.session, Some("regular"));
        // 봉 수는 그대로다 — 그래서 카운트만 보면 이 사고가 드러나지 않는다.
        assert_eq!(acc.candles.len(), raw.len());
        // ts_end 관계: 시작 라벨 + 주기 = 원문 끝 라벨.
        assert_eq!(close.ts + 60, raw_close.ts);
    }

    /// OutBlock 헤더(장 운영 구간·시차)는 첫 페이지 값으로 고정되고 이후 페이지가
    /// 덮어쓰지 않는다 — LS 에 미장 캘린더 TR 이 없어 이 값이 부분 대체재다.
    #[test]
    fn chart_fetch_absorbs_the_first_market_hours_header_only() {
        let mut acc = OverseasChartFetch::new("g3203");
        acc.absorb_header(
            &json!({ "g3203OutBlock": { "s_time": "093000", "e_time": "160000", "timediff": "-13" } }),
            "g3203OutBlock",
        );
        acc.absorb_header(
            &json!({ "g3203OutBlock": { "s_time": "040000", "e_time": "200000", "timediff": "-14" } }),
            "g3203OutBlock",
        );
        assert_eq!(acc.market_open_local, "093000");
        assert_eq!(acc.market_close_local, "160000");
        assert_eq!(acc.timediff, "-13");
    }

    /// 연속 페이지가 겹쳐도 같은 분이 두 번 실리지 않고 오름차순으로 정렬된다.
    #[test]
    fn chart_fetch_finish_sorts_and_dedupes_by_ts() {
        let mut acc = OverseasChartFetch::new("g3203");
        let page = json!({
            "g3203OutBlock1": [
                { "date": "20260807", "loctime": "093100", "close": 2, "exevol": 1 },
                { "date": "20260807", "loctime": "093000", "close": 1, "exevol": 1 },
                { "date": "20260807", "loctime": "093000", "close": 1, "exevol": 1 }
            ]
        });
        acc.candles.extend(parse_g3203_candles(&page));
        acc.finish();
        assert_eq!(acc.candles.len(), 2);
        assert!(acc.candles[0].ts < acc.candles[1].ts);
    }

    // ---- 응답 기반 종료 판정 (2026-08-09 실측 고정) --------------------------

    /// 커서 센티널은 **`99999999`/`999999` 처럼 전부 9** 인 값이다.
    ///
    /// 되돌리면(항상 false 를 반환하게 하면) 아래
    /// `overseas_cursor_reset_loop_terminates_on_the_sentinel` 가 무한 순환을
    /// 감지해 실패한다.
    #[test]
    fn sentinel_cursor_is_all_nines_and_nothing_else() {
        assert!(
            cursor_is_sentinel("99999999"),
            "g3204 cts_date 마지막 페이지"
        );
        assert!(cursor_is_sentinel(" 99999999 "), "공백은 무시한다");
        // 실제 날짜/시각 커서는 센티널이 아니다.
        assert!(!cursor_is_sentinel("20120403"));
        assert!(!cursor_is_sentinel("20990909"));
        assert!(
            !cursor_is_sentinel(""),
            "빈 커서는 센티널이 아니라 불완전 pagination 오류다"
        );
        // 9 가 6자리 미만이면 커서 형식 자체가 아니다 — 오탐을 막는다.
        assert!(!cursor_is_sentinel("999"));
    }

    /// **종료 신호는 본문이 아니라 응답 헤더에 있다.**
    ///
    /// 실측(2026-08-09, g3204/t8451 4콜): `body.tr_cont = null`, 응답 헤더
    /// `tr_cont = 'Y'`(더 있음) / `'N'`(끝). 종전 구현은 `resp.text()` 로 본문만
    /// 소비하고 헤더를 버려서 명세가 정의한 유일한 공식 신호를 못 봤다.
    ///
    /// 되돌리기 검증: `post_overseas_chart` 가 헤더 대신 `String::new()` 를 쓰게
    /// 하면 1급 신호가 영영 안 들어오므로 walk 이 커서 규칙에만 의존하게 된다 —
    /// 그 회귀는 이 테스트가 아니라 위 우선순위 테스트가 잡지 못하므로, 헤더를
    /// 실제로 읽는 함수 자체를 여기서 고정한다.
    #[test]
    fn tr_cont_comes_from_the_response_header_not_the_body() {
        use reqwest::header::{HeaderMap, HeaderValue};
        let mut h = HeaderMap::new();
        assert_eq!(tr_cont_header(&h), "", "헤더 부재 = 말하지 않았다");
        h.insert("tr_cont", HeaderValue::from_static("Y"));
        assert_eq!(tr_cont_header(&h), "Y");
        h.insert("tr_cont", HeaderValue::from_static(" N "));
        assert_eq!(tr_cont_header(&h), "N", "공백을 다듬는다");
        h.insert("tr_cont_key", HeaderValue::from_static(" page-2 "));
        assert_eq!(tr_cont_key_header(&h), "page-2");
        // 헤더가 없으면 종료를 단정하지 않는다 — 커서 규칙으로 폴백해야 한다.
        let bare = HeaderMap::new();
        assert_eq!(
            continuation_after_page(
                &tr_cont_header(&bare),
                500,
                ("20240808", "999999"),
                ("", "")
            )
            .unwrap(),
            None
        );
    }

    /// 종료 신호 다섯 가지가 **우선순위대로** 판정된다.
    ///
    /// 되돌리기 검증: `continuation_after_page` 에서 `tr_cont` 분기를 지우면 1급
    /// 케이스가 `None`(계속)으로 떨어져 실패하고, 센티널 분기를 지우면 2급 케이스가
    /// `None` 이 되어 실패한다.
    #[test]
    fn response_signals_decide_the_end_in_priority_order() {
        // 0행이면 커서를 볼 것도 없다.
        assert_eq!(
            continuation_after_page("Y", 0, ("20240808", "999999"), ("", "")).unwrap(),
            Some(EndSignal::NoData),
            "0행 + tr_cont=Y 여도 더 받을 것이 없다"
        );
        // 1급: 명세 필드. 실측 — g3204 AAPL Y 전량 1페이지(16행) 응답 헤더가 'N'.
        assert_eq!(
            continuation_after_page("N", 16, ("99999999", "999999"), ("", "")).unwrap(),
            Some(EndSignal::TrContN)
        );
        assert_eq!(
            continuation_after_page("n", 500, ("20240808", "999999"), ("", "")).unwrap(),
            Some(EndSignal::TrContN),
            "대소문자를 가리지 않는다"
        );
        // 2급: 헤더가 없거나 계속이라고 해도 `cts_date` 센티널이면 끊는다.
        assert_eq!(
            continuation_after_page("", 316, ("99999999", "999999"), ("20120403", "999999"))
                .unwrap(),
            Some(EndSignal::CursorSentinel)
        );
        assert_eq!(
            continuation_after_page("Y", 316, ("99999999", "999999"), ("20120403", "999999"))
                .unwrap(),
            Some(EndSignal::CursorSentinel),
            "헤더가 Y 라고 우겨도 센티널을 되돌려 보내면 첫 페이지로 리셋된다"
        );
        // **보조 커서는 신호가 아니다.** 실측 g3204 D page1 은 rows=500, 헤더 Y,
        // cts_date=20240808 인데 cts_info 는 이미 999999 다. 여기서 끊으면 모든
        // 일봉 walk 이 1페이지(500행 ≈ 2년)로 조용히 잘린다.
        assert_eq!(
            continuation_after_page("", 500, ("20240808", "999999"), ("", "")).unwrap(),
            None,
            "cts_info=999999 는 계속 페이지에서도 나온다 — 종료 신호가 아니다"
        );
        // 빈/정체 커서는 종료 근거가 아니다. 행이 있는 페이지에서는 즉시 실패한다.
        assert!(continuation_after_page("", 42, ("", ""), ("", "")).is_err());
        assert!(continuation_after_page("", 500, ("20240716", ""), ("20240716", "")).is_err());
        // 계속: 실측 g3204 AAPL D page1 — 헤더 Y, 커서가 전진한다.
        assert_eq!(
            continuation_after_page("Y", 500, ("20240808", "999999"), ("", "")).unwrap(),
            None
        );
        // 헤더 부재는 "계속하라"가 아니라 "말하지 않았다" — 커서로 판정한다.
        assert_eq!(
            continuation_after_page("", 500, ("20240808", "999999"), ("", "")).unwrap(),
            None
        );
    }

    /// **무한 순환 회귀 테스트** — g3204 커서는 바닥에서 "끝"이 아니라 "처음"으로
    /// 돌아간다(AAPL D `[19850101, 20140401]` 실측):
    ///
    /// ```text
    /// page1 rows=500 보낸('','')                 받은('20120403','999999')
    /// page2 rows=316 보낸('20120403','999999')   받은('99999999','999999')  ← 바닥
    /// page3 rows=500 보낸('99999999','999999')   받은('20120403','999999')  ← 리셋!
    /// ```
    ///
    /// 종전 판정(`빈 커서 || 제자리`)은 커서가 `20120403 ↔ 99999999` 로 번갈아
    /// 오므로 절대 걸리지 않고 `max_pages` 를 전부 태웠다 — 그것이 실측 "43키
    /// truncated"(데이터는 이미 완전, 라벨만 거짓)의 정체다.
    ///
    /// 되돌리기 검증: `continuation_after_page` 의 센티널 분기를 지우면 이 walk 이
    /// 40페이지 상한까지 돌아 `pages == CAP` 로 실패한다(직접 확인함).
    #[test]
    fn overseas_cursor_reset_loop_terminates_on_the_sentinel() {
        // 실측 응답 시퀀스를 커서 → (행수, 다음 커서)로 고정한다. tr_cont 헤더는
        // **일부러 비워** 커서 판정만으로 끝나는지를 본다.
        let respond = |cur: (&str, &str)| -> (usize, (String, String)) {
            match cur {
                ("", "") => (500, ("20120403".into(), "999999".into())),
                ("20120403", "999999") => (316, ("99999999".into(), "999999".into())),
                // 센티널을 되돌려 보내면 LS 는 첫 페이지를 다시 준다.
                ("99999999", "999999") => (500, ("20120403".into(), "999999".into())),
                other => panic!("실측에 없는 커서 {other:?}"),
            }
        };
        const CAP: u32 = 40;
        let mut cur = (String::new(), String::new());
        let mut pages: u32 = 0;
        let mut rows_total = 0usize;
        let mut end: Option<EndSignal> = None;
        while pages < CAP {
            let (rows, next) = respond((cur.0.as_str(), cur.1.as_str()));
            let verdict = continuation_after_page(
                "",
                rows,
                (next.0.as_str(), next.1.as_str()),
                (cur.0.as_str(), cur.1.as_str()),
            )
            .unwrap();
            pages += 1;
            rows_total += rows;
            if let Some(sig) = verdict {
                end = Some(sig);
                break;
            }
            cur = next;
        }
        assert_eq!(
            end,
            Some(EndSignal::CursorSentinel),
            "센티널에서 끝나야 한다"
        );
        assert_eq!(pages, 2, "실측대로 2페이지에 바닥이다 (종전 구현은 40)");
        assert_eq!(rows_total, 816, "500 + 316 — 데이터는 종전과 같다");
    }

    /// 재시도 소진 오류는 **타입으로** 구분된다 — 호출부가 문장 매칭이 아니라
    /// downcast 로 "끝이 아니라 일시 장애"를 판정할 수 있어야 한다.
    ///
    /// 되돌리기 검증: 이 오류를 `anyhow!("...")` 문자열로 되돌리면 downcast 가
    /// `None` 이 되어 실패한다.
    #[test]
    fn throttle_exhaustion_is_a_typed_error_not_a_string() {
        let err = anyhow::Error::new(OverseasThrottleExhausted {
            tr: "g3204".into(),
            target: "82AAPL/D".into(),
            pages: 3,
            retries: 8,
            last_body: "HTTP 500".into(),
        })
        // 호출부는 `with_context` 로 감싼 뒤에도 알아볼 수 있어야 한다.
        .context("ls g3204 AAPL/D");
        let found = err
            .downcast_ref::<OverseasThrottleExhausted>()
            .expect("context 체인을 통과해 downcast 돼야 한다");
        assert_eq!(found.pages, 3);
        assert_eq!(found.retries, 8);
    }
}

/// U11 tests inject already-received raw pages through the same paging loop.
/// The production caller above still owns the existing coordinator transport.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
async fn minute_chart_walk<F, Fut>(
    code: &str,
    ncnt: u32,
    start_yyyymmdd: &str,
    end_yyyymmdd: &str,
    exchgubun: &str,
    max_pages: u32,
    since_ts: Option<i64>,
    max_transient_attempts: u32,
    send: F,
) -> Result<MinuteWalk>
where
    F: FnMut(Value, String, bool) -> Fut,
    Fut: std::future::Future<Output = Result<CoordinatedResponse>>,
{
    minute_chart_walk_with_progress(
        code,
        ncnt,
        start_yyyymmdd,
        end_yyyymmdd,
        exchgubun,
        max_pages,
        since_ts,
        max_transient_attempts,
        None,
        send,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn minute_chart_walk_with_progress<F, Fut>(
    code: &str,
    ncnt: u32,
    start_yyyymmdd: &str,
    end_yyyymmdd: &str,
    exchgubun: &str,
    max_pages: u32,
    since_ts: Option<i64>,
    max_transient_attempts: u32,
    progress: Option<MinuteWalkProgress>,
    mut send: F,
) -> Result<MinuteWalk>
where
    F: FnMut(Value, String, bool) -> Fut,
    Fut: std::future::Future<Output = Result<CoordinatedResponse>>,
{
    let edate = if end_yyyymmdd.trim().is_empty() {
        "99999999"
    } else {
        end_yyyymmdd
    };
    let mut out: Vec<Candle> = Vec::new();
    let mut cts_date = String::new();
    let mut cts_time = String::new();
    let mut rate_limit_retries: u32 = 0;
    let mut empty_page_retries: u32 = 0;
    let mut pages: u32 = 0;
    // Set ONLY when the walk reaches a genuine end: cts exhausted/unchanged after
    // a data page, IGW40011, or a parseable zero-row FIRST page (genuine-empty).
    // Falling out of the loop any other way (empty-page retries exhausted, page
    // cap) means truncation → Err, never a silent partial Ok.
    let mut genuine_end = false;
    let mut termination = "page_cap";
    let mut response_hashes = Vec::new();
    // Page backward via the cts cursor. LS t8452 is strictly 1 req/sec — under
    // load a page can transiently return a rate-limit (HTTP 500 IGW00201), which
    // is NOT the end of data. Retry the SAME cursor with backoff; a persistent
    // block or any other HTTP error returns Err (NOT a silent partial Ok) so the
    // backfill never marks a truncated symbol as completed — the old silent-break
    // path is what left thousands of symbols shallow with errors=0.
    while pages < max_pages {
        // Global ≤1 req/sec gate (shared with daily updater / live eval).
        let body = serde_json::json!({
            "t8452InBlock": {
                "shcode": code,
                "ncnt": ncnt,
                "qrycnt": 500,
                "nday": "0",
                "sdate": start_yyyymmdd,
                "stime": "",
                "edate": edate,
                "etime": "",
                "cts_date": cts_date,
                "cts_time": cts_time,
                "comp_yn": "N",
                "exchgubun": exchgubun,
            }
        });
        // Read the body regardless of HTTP status so we can tell a rate-limit
        // (HTTP 500 rsp_cd IGW00201 "호출 거래건수를 초과") — transient, retried on
        // the SAME cursor — apart from a genuine empty (HTTP 200 no rows, or
        // IGW40011) which ends the walk with Ok, and any other error which is
        // returned as Err. Only Ok results may be marked backfill-complete.
        let response = send(
            body,
            format!("{cts_date}:{cts_time}"),
            !cts_date.is_empty() || !cts_time.is_empty(),
        )
        .await?;
        let status_ok = response.status_ok();
        let status_code = response.status.map(|status| status.as_u16()).unwrap_or(0);
        let network_err = response.network_error.is_some();
        let retry_after = response
            .headers
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok());
        let body_text = response.body;
        response_hashes.push(crate::calendar_contract::hash(body_text.as_bytes()));
        // Genuine "no data for this code/exchange" (IGW40011) ends the walk with
        // Ok on ANY HTTP status — check before the throttle path so a real empty
        // is never retried into an Err.
        if body_text.contains("IGW40011") {
            genuine_end = true;
            termination = "provider_no_data";
            break;
        }
        // Transient throttle. HTTP 500 + IGW00201 ("호출 거래건수를 초과") is the
        // documented shape, but under a sustained sweep LS also returns bare /
        // empty-body 5xx that carry NO IGW00201 marker (measured on the NXT pass:
        // every genuine-empty came back as a plain 500). Treat ANY non-2xx (and
        // network errors) as retriable on the SAME cursor — NOT a fatal Err — or a
        // merely-throttled genuine-empty is misread as a hard failure and never
        // settles. A 200-with-IGW00201 body is still never taken as genuine-empty.
        let rate_limited = network_err
            || !status_ok
            || body_text.contains("IGW00201")
            || body_text.contains("거래건수를 초과");
        if rate_limited {
            rate_limit_retries += 1;
            if rate_limit_retries >= max_transient_attempts.max(1) {
                // Persistent block: surface as Err. Returning Ok(partial/empty)
                // here made the backfill mark this symbol completed forever.
                return Err(anyhow!(
                        "ls t8452 throttled/errored persistently status={status_code} for {code}/{ncnt}m (page {pages}): {}{}",
                        body_text.chars().take(120).collect::<String>(),
                        retry_after
                            .map(|seconds| format!(" retry_after_seconds={seconds}"))
                            .unwrap_or_default()
                    ));
            }
            tokio::time::sleep(ls_retry_delay(rate_limit_retries)).await;
            continue; // retry the SAME cursor (do not advance cts)
        }
        rate_limit_retries = 0;
        // Reaching here means HTTP 2xx (all non-2xx retried/Err'd above).
        let payload: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
        let rows = parse_t8452_candles(&payload);
        if rows.is_empty() {
            // Genuine-empty ONLY when the FIRST page answers with a PARSEABLE
            // body and zero rows (common: NXT-unlisted symbols) — accept cheaply.
            // An empty/unparseable 200 body (throttle cutting the response
            // mid-stream) or an empty page MID-pagination is suspicious
            // (rate-limiting has been observed to surface as empty bursts), so
            // re-ask the same cursor twice, then fall out WITHOUT genuine_end so
            // the truncation check below returns Err instead of a partial Ok.
            if pages == 0 && !payload.is_null() {
                genuine_end = true;
                termination = "empty_first_page";
                break;
            }
            if empty_page_retries < 2 {
                empty_page_retries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                continue;
            }
            termination = "empty_page_exhausted";
            break; // genuine_end stays false → Err below
        }
        empty_page_retries = 0;
        let ob = payload.get("t8452OutBlock");
        let next_date = ob
            .and_then(|b| b.get("cts_date"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let next_time = ob
            .and_then(|b| b.get("cts_time"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        // 유계 모드(`since_ts`): 이 페이지에 하한 이전 봉이 섞여 있으면 요청
        // 구간을 다 받은 것이므로 커서를 더 따라가지 않는다 — 정상 종료다.
        let reached_since = since_ts.is_some_and(|s| rows.iter().any(|c| c.ts < s));
        pages += 1;
        out.extend(rows);
        if let Some(progress) = &progress {
            *progress.lock().expect("today minute progress") = Some(MinuteWalk {
                rows: out.clone(),
                pages,
                termination: "in_progress".into(),
                generation_id: crate::calendar_contract::hash(&serde_json::to_vec(
                    &response_hashes,
                )?),
                boundary_proven: false,
            });
        }
        if reached_since {
            termination = "previous_day";
            genuine_end = true;
            break;
        }
        if next_date.is_empty() || (next_date == cts_date && next_time == cts_time) {
            genuine_end = true;
            termination = "cursor_end";
            break; // cursor signals the real end of history
        }
        cts_date = next_date;
        cts_time = next_time;
    }
    if !genuine_end && since_ts.is_none() {
        // 전체 walk(백필) 모드에서만 절단 = Err. Pagination stopped before the
        // true start of history (empty-page retries exhausted, unparseable body,
        // or the page cap): a truncated partial must surface as Err — Ok here is
        // exactly what let run_backfill mark rate-limited symbols completed with
        // shallow stores.
        //
        // 유계 모드는 반대다. "있는 만큼만 오늘 봉을 얹는다"가 목적이고 병합이
        // ts upsert 라 부분 결과가 과거 확정봉을 훼손할 수 없으므로, 페이지
        // 상한/재시도 소진도 부분 성공(Ok)으로 돌려준다.
        return Err(anyhow!(
            "ls t8452 truncated for {code}/{ncnt}m after {pages} pages ({} bars) — \
                 pagination ended before history start",
            out.len()
        ));
    }
    out.sort_by_key(|c| c.ts);
    if progress.is_none() {
        out.dedup_by_key(|c| c.ts);
    } else {
        out.dedup(); // Only equal OHLCV may collapse; conflicts reach today projection.
    }
    Ok(MinuteWalk {
        rows: out,
        pages,
        termination: termination.into(),
        generation_id: crate::calendar_contract::hash(&serde_json::to_vec(&response_hashes)?),
        boundary_proven: genuine_end,
    })
}

#[cfg(test)]
mod u11_walk_tests {
    use super::*;
    fn response(payload: Value) -> CoordinatedResponse {
        CoordinatedResponse {
            status: Some(reqwest::StatusCode::OK),
            headers: Default::default(),
            body: payload.to_string(),
            sent_at: "2026-09-04T02:00:00Z".into(),
            attempts: 1,
            network_error: None,
        }
    }
    #[tokio::test(start_paused = true)]
    async fn n13_u11_provider_walk_cap_boundary_timeout_and_exact_axis() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let result=minute_chart_walk("005930",1,"","","N",3,Some(0),12,move|body,_,_|{
   assert_eq!(body["t8452InBlock"]["exchgubun"],"N");assert_eq!(body["t8452InBlock"]["qrycnt"],500);
   let page=counter.fetch_add(1,Ordering::SeqCst);
   async move {Ok(response(serde_json::json!({"t8452OutBlock":{"cts_date":"20260904","cts_time":format!("{:06}",100000-page)},"t8452OutBlock1":[{"date":"20260904","time":"090100","open":100,"high":103,"low":99,"close":102,"jdiff_vol":10}]})))}
  }).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(result.pages, 3);
        assert_eq!(result.termination, "page_cap");
        assert!(!result.boundary_proven);
        let raw: Value = serde_json::from_str(include_str!(
            "../../contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-1m-response.json"
        ))
        .unwrap();
        let result = minute_chart_walk("005930", 1, "", "", "K", 3, Some(0), 12, move |_, _, _| {
            let p = raw["payload"].clone();
            async move { Ok(response(p)) }
        })
        .await
        .unwrap();
        assert_eq!(result.rows.len(), 381);
        assert_eq!(result.pages, 1);
        assert_eq!(result.termination, "cursor_end");
        assert!(result.boundary_proven);
        let timed = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            minute_chart_walk("005930", 1, "", "", "U", 3, Some(0), 12, |_, _, _| {
                std::future::pending::<Result<CoordinatedResponse>>()
            }),
        )
        .await;
        assert!(timed.is_err());
    }
}

// Uses the actual walker; scenarios alter only loopback-equivalent responses.
#[cfg(test)]
pub(crate) async fn n13_u11_repair_walk_fixture(
    since: i64,
    progress: MinuteWalkProgress,
    scenario: &str,
) -> Result<MinuteWalk> {
    let mut calls = 0;
    minute_chart_walk_with_progress("999993",1,"","","K",3,Some(since),12,Some(progress),move |_,_,_| {
        calls+=1; let page=calls; let scenario=scenario.to_owned();
        async move {
            if page>1 && scenario=="timeout" { return std::future::pending::<Result<CoordinatedResponse>>().await; }
            if page>1 && scenario=="error" { return Err(anyhow!("mock second-page failure")); }
            let row=serde_json::json!({"date":"20260904","time":"090100","open":100,"high":103,"low":99,"close":102,"jdiff_vol":10});
            let mut rows=vec![row.clone()];
            for time in ["090200","090300"] { let mut next=row.clone();next["time"]=serde_json::json!(time);rows.push(next); }
            if scenario=="conflict" { let mut conflicting=row.clone();conflicting["close"]=serde_json::json!(101);conflicting["jdiff_vol"]=serde_json::json!(11);rows.push(conflicting); }
            if scenario=="equal" { rows.push(row); }
            Ok(CoordinatedResponse {status:Some(reqwest::StatusCode::OK),headers:Default::default(),body:serde_json::json!({"t8452OutBlock":{"cts_date":if scenario=="timeout"||scenario=="error" {"20260904"}else{""},"cts_time":"090000"},"t8452OutBlock1":rows}).to_string(),sent_at:"2026-09-04T02:00:00Z".into(),attempts:1,network_error:None})
        }
    }).await
}
