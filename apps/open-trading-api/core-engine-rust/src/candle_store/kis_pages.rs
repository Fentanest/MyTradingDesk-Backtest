//! KH-1: core-owned request windows and inner pages. A short daily suffix must
//! walk its remaining prefix using the provider response and cursor;
//! no short page proves provider exhaustion. Raw responses are saved
//! before merge; pending commits replay without buying the page again.
use super::*;
use crate::candle_ingestion::{EndProof, ProviderProof};
use crate::candle_ingestion_fetch::{index_bucket_start, index_next_bucket};

// A shared general-purpose client may transparently retry protocol NACKs or
// follow redirects. Page reservations authorize exactly one gateway delivery.
static PAGE_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    crate::net_egress::ipv4_client_builder()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(0)
        .http1_only()
        .build()
        .expect("KIS single-send HTTP client")
});

pub(crate) const COORDINATE_CAP: u32 = 512;
pub(crate) const EXECUTION_CAP: u64 = 131_072;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Termination {
    RangeComplete,
    ProviderExhausted,
    RangeUnverified,
    NoProgress,
    CapReached,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cursor {
    pub start: i64,
    pub end: i64,
    pub window_start: i64,
    pub window_end: i64,
    pub inner_end: i64,
    pub unit: i64,
    pub window_units: i64,
    pub page_size: usize,
    pub short_seen: bool,
    // Traversal may finish while these labels still lack storage/coverage proof.
    #[serde(default)]
    pub label_unverified: bool,
    pub termination: Option<Termination>,
}
impl Cursor {
    pub(super) fn new(period: &str, start: &str, end: &str) -> Result<Self> {
        let minute = period == "1m";
        let date = |s: &str| -> Result<i64> {
            let d = NaiveDate::parse_from_str(s, "%Y%m%d")?;
            Ok(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
                - if minute { crate::util::KST_OFFSET_SECS } else { 0 })
        };
        let mut start = date(start)?;
        let mut end = date(end)? + if minute { 24 * 3600 - 60 } else { 0 };
        anyhow::ensure!(start <= end, "invalid KIS range");
        let unit = if minute { 60 } else { 86400 };
        let window_units = match period {
            "1m" => 1440,
            "D" => 90,
            "W" => 665,
            "M" => 1460,
            "Y" => 10000,
            _ => anyhow::bail!("fallback_unsupported"),
        };
        if matches!(period, "W" | "M" | "Y") {
            start = Self::bucket_start(period, start);
            end = Self::bucket_end(period, end);
        }
        let mut window_start = start.max(end - (window_units - 1) * unit);
        if matches!(period, "W" | "M" | "Y") {
            window_start = Self::bucket_start(period, window_start);
        }
        Ok(Self {
            start,
            end,
            window_start,
            window_end: end,
            inner_end: end,
            unit,
            window_units,
            page_size: if minute { 120 } else { 100 },
            short_seen: false,
            label_unverified: false,
            termination: None,
        })
    }
    fn bucket_start(period: &str, ts: i64) -> i64 {
        index_bucket_start(period, DateTime::from_timestamp(ts, 0).unwrap().date_naive())
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
    }
    fn bucket_end(period: &str, ts: i64) -> i64 {
        let date = DateTime::from_timestamp(ts, 0).unwrap().date_naive();
        index_next_bucket(period, index_bucket_start(period, date))
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() - 86400
    }
    // Never replay old partial-window responses as complete bucket evidence.
    fn check_period_bounds(&self, period: &str) -> Result<()> {
        if matches!(period, "W" | "M" | "Y") {
            anyhow::ensure!(
                [self.start, self.end, self.window_start, self.window_end, self.inner_end]
                    .iter().all(|&ts| DateTime::from_timestamp(ts, 0).is_some()),
                "invalid KIS period cursor"
            );
            anyhow::ensure!(
                self.start == Self::bucket_start(period, self.start)
                    && self.window_start == Self::bucket_start(period, self.window_start)
                    && self.end == Self::bucket_end(period, self.end)
                    && self.window_end == Self::bucket_end(period, self.window_end)
                    && self.inner_end == Self::bucket_end(period, self.inner_end),
                "partial KIS period cursor requires from-scratch restart"
            );
        }
        Ok(())
    }
    pub(super) fn finished(&self) -> bool {
        matches!(
            self.termination,
            Some(Termination::RangeComplete | Termination::ProviderExhausted)
        )
    }
    fn cap(&mut self) {
        self.termination = Some(if self.short_seen {
            Termination::RangeUnverified
        } else {
            Termination::CapReached
        });
    }
    /// Count raw (pre-filter/dedup) rows. An exact-cap response always requires
    /// another inner request, including a response touching the window floor.
    fn advance(
        &mut self,
        period: &str,
        raw_count: usize,
        oldest: Option<i64>,
        retention: Option<(i64, &str)>,
    ) -> &'static str {
        if let Some((floor, evidence)) = retention {
            if !evidence.is_empty() && self.inner_end < floor {
                self.termination = Some(Termination::ProviderExhausted);
                return "provider_exhausted: verified retention boundary";
            }
        }
        // U10's observed D pages can return a short suffix even when earlier
        // rows are supplied by the same query restricted to the remaining prefix.
        if period == "D" && raw_count > 0 && raw_count < self.page_size {
            self.short_seen = true;
            let Some(oldest) = oldest.filter(|&v| v >= self.window_start && v <= self.inner_end) else {
                self.termination = Some(Termination::NoProgress);
                return "no_progress: short daily page has no in-window rows";
            };
            if oldest > self.window_start {
                self.inner_end = oldest - self.unit;
                return "inner_page: short daily suffix; prefix remains unverified";
            }
        }
        if raw_count >= self.page_size {
            let Some(next) = oldest.and_then(|v| {
                let floor = if matches!(period, "W" | "M" | "Y") {
                    Self::bucket_start(period, v)
                } else { v };
                floor.checked_sub(self.unit)
            }) else {
                self.termination = Some(Termination::NoProgress);
                return "no_progress: full page has no in-window rows";
            };
            if next >= self.inner_end {
                self.termination = Some(Termination::NoProgress);
                return "no_progress: inner cursor did not decrease";
            }
            // The floor was reached with a full page. Probe the same floor once
            // to distinguish inclusive repetition from a completed inner range.
            if next < self.window_start {
                let probe_end = if matches!(period, "W" | "M" | "Y") {
                    Self::bucket_end(period, self.window_start)
                } else { self.window_start };
                if self.inner_end == probe_end {
                    self.termination = Some(Termination::NoProgress);
                    return "no_progress: repeated full boundary page";
                }
                self.inner_end = probe_end;
            } else {
                self.inner_end = next;
            }
            return "inner_page: response limit reached";
        }
        self.short_seen = true;
        if self.window_start == self.start {
            self.termination = Some(Termination::RangeComplete);
            return "range_complete: all requested windows consumed";
        }
        self.window_end = self.window_start - self.unit;
        self.window_start = self
            .start
            .max(self.window_end - (self.window_units - 1) * self.unit);
        if matches!(period, "W" | "M" | "Y") {
            self.window_start = Self::bucket_start(period, self.window_start);
        }
        self.inner_end = self.window_end;
        "window_complete: short page; older windows remain unverified"
    }
    pub(super) fn date(&self, ts: i64) -> String {
        DateTime::from_timestamp(ts + if self.unit == 60 { crate::util::KST_OFFSET_SECS } else { 0 }, 0)
            .unwrap()
            .format("%Y%m%d")
            .to_string()
    }
    fn query(&self, venue: &str, period: &str) -> Vec<(String, String)> {
        let mut q = vec![
            ("venue".into(), kis_market_code(venue).into()),
            ("period".into(), period.into()),
            ("from".into(), self.date(self.window_start)),
            ("to".into(), self.date(self.inner_end)),
        ];
        if self.unit == 60 {
            q.push((
                "time".into(),
                DateTime::from_timestamp(self.inner_end + crate::util::KST_OFFSET_SECS, 0)
                    .unwrap()
                    .format("%H%M%S")
                    .to_string(),
            ));
        }
        q
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageProof {
    pub request: Value,
    pub response_hash: String,
    pub provider_document_id: String,
    pub reason: String,
    pub cursor_before: Cursor,
    pub cursor_after: Cursor,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pending {
    pub provider: ProviderProof,
    pub page: PageProof,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journal {
    pub cursor: Cursor,
    pub calls: u32,
    pub call_cap: u32,
    pub execution_cap: u64,
    pub deadline_utc: i64,
    // A checkpoint carries physical budgets, but downtime is not collection
    // runtime. Clones retain this flag; loading a new campaign run clears it.
    #[serde(skip)]
    deadline_started: bool,
    /// BT #160: which per-run cap stopped the walk (calls / physical_calls /
    /// deadline / execution_calls). Cleared when the run budget is reset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_reason: Option<String>,
    pub pages: Vec<PageProof>,
    pub pending: Option<Pending>,
    /// Pages whose raw response is already durable and whose cursor advance is
    /// recorded, but whose rows are not merged yet (batched backfill commit).
    /// A restart merges them from the raw files without any provider call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub staged: Vec<Pending>,
}
impl Journal {
    pub(super) fn new(period: &str, start: &str, end: &str) -> Result<Self> {
        Ok(Self {
            cursor: Cursor::new(period, start, end)?,
            calls: 0,
            call_cap: COORDINATE_CAP,
            execution_cap: EXECUTION_CAP,
            deadline_utc: Utc::now().timestamp() + 300,
            deadline_started: true,
            cap_reason: None,
            pages: vec![],
            pending: None,
            staged: vec![],
        })
    }

    /// Re-open a walk that ended only because this run spent its page budget.
    /// The cursor and page proofs stay; only the per-run counters restart.
    /// `cap()` records `RangeUnverified` instead of `CapReached` once any short
    /// page was seen (every 1m walk past its first day), and it is the only
    /// writer of `RangeUnverified`; both therefore mean "stopped at the cap".
    /// Returns whether the budget was reset. Any other state (no progress, an
    /// unreplayed page, a finished walk) keeps its fail-closed contract.
    pub(super) fn reset_run_budget_for_resume(&mut self) -> bool {
        if !matches!(
            self.cursor.termination,
            Some(Termination::CapReached | Termination::RangeUnverified)
        )
            || self.pending.is_some()
            || !self.staged.is_empty()
        {
            return false;
        }
        self.calls = 0;
        self.deadline_utc = Utc::now().timestamp() + 300;
        self.deadline_started = true;
        self.cursor.termination = None;
        self.cap_reason = None;
        true
    }

    fn start_run(&mut self) {
        if !self.deadline_started {
            self.deadline_utc = Utc::now().timestamp() + 300;
            self.deadline_started = true;
        }
    }
}

// U10 index D uses the same durable reservation/proof walk, with the official
// 50-row response cap and 49-calendar-day windows. No stock price adjustment.
pub(super) fn reimport_cursor(task: &UpdateTask, start: &str, end: &str) -> Result<Cursor> {
    let mut c = Cursor::new(&task.period, start, end)?;
    if task.venue == "index/krx" {
        anyhow::ensure!(task.period == "D", "index reimport is daily only");
        c.page_size = 50;
        c.window_units = 49;
        c.window_start = c.start.max(c.end - 48 * c.unit);
    }
    Ok(c)
}
pub(super) fn parse_task_rows(task: &UpdateTask, payload: &Value, cursor: &Cursor) -> Result<Vec<Candle>> {
    if task.venue != "index/krx" { return parse_rows(payload, cursor); }
    let mut rows = Vec::new();
    for row in payload["output2"].as_array().context("KIS index output2 missing")? {
        let date = NaiveDate::parse_from_str(row["stck_bsop_date"].as_str().context("KIS index date missing")?, "%Y%m%d")?;
        let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        if ts < cursor.window_start || ts > cursor.inner_end { continue; }
        rows.push(Candle::new(ts, kis_daily_number(row, "bstp_nmix_oprc")?,
            kis_daily_number(row, "bstp_nmix_hgpr")?, kis_daily_number(row, "bstp_nmix_lwpr")?,
            kis_daily_number(row, "bstp_nmix_prpr")?, kis_daily_number(row, "acml_vol")?));
    }
    rows.sort_by_key(|r| r.ts);
    anyhow::ensure!(rows.windows(2).all(|w| w[0].ts != w[1].ts), "duplicate index date");
    Ok(rows)
}

pub(super) fn parse_rows(payload: &Value, cursor: &Cursor) -> Result<Vec<Candle>> {
    let mut rows = if cursor.unit != 60 {
        parse_kis_daily_rows(payload)?
    } else {
        let raw = payload["output2"]
            .as_array()
            .context("KIS minute output2 missing")?;
        let mut rows = Vec::new();
        let mut originals = BTreeMap::new();
        for row in raw {
            let date = row["stck_bsop_date"]
                .as_str()
                .context("KIS minute date missing")?;
            // Holidays return a previous trading day's rows, even with PW=N.
            // Filter dates before interpreting price values for this request.
            if date != cursor.date(cursor.window_start) {
                continue;
            }
            let time = row["stck_cntg_hour"]
                .as_str()
                .context("KIS minute time missing")?;
            let local =
                chrono::NaiveDateTime::parse_from_str(&format!("{date}{time}"), "%Y%m%d%H%M%S")?;
            let ts = local.and_utc().timestamp() - crate::util::KST_OFFSET_SECS;
            if ts < cursor.window_start || ts > cursor.inner_end {
                continue;
            }
            if let Some(previous) = originals.insert(ts, row) {
                anyhow::ensure!(previous == row,
                    "KIS minute normalization collision: distinct raw rows at {date} {time}");
            }
            rows.push(Candle::new(
                ts,
                kis_daily_number(row, "stck_oprc")?,
                kis_daily_number(row, "stck_hgpr")?,
                kis_daily_number(row, "stck_lwpr")?,
                kis_daily_number(row, "stck_prpr")?,
                kis_daily_number(row, "cntg_vol")?,
            ));
        }
        rows
    };
    rows.retain(|r| r.ts >= cursor.window_start && r.ts <= cursor.inner_end);
    rows.sort_by_key(|r| r.ts);
    rows.dedup_by_key(|r| r.ts);
    Ok(rows)
}

/// P8 NXT 1m timestamp label convention is not yet verified in fixtures;
/// park `nxt:1m` before any KIS HTTP request or cursor reservation rather
/// than guessing bar-start/bar-end labels or wasting KIS API calls.
fn is_parked_minute_venue(venue: &str, period: &str) -> bool {
    period == "1m" && normalize_venue(venue) == "nxt"
}

/// Storage only: cursor bounds/oldest/next always use parse_rows' raw labels.
/// KH-0 proves KRX regular continuous labels and its closing print. Other
/// windows need retained provider samples (P8); do not infer their labels.
fn normalize_minute_storage(rows: &mut Vec<Candle>, venue: &str) -> Result<Vec<i64>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let contract = crate::calendar_contract::Contract::load_shared()?;
    normalize_minute_storage_with_contract(rows, venue, &contract)
}

fn normalize_minute_storage_with_contract(
    rows: &mut Vec<Candle>,
    venue: &str,
    contract: &crate::calendar_contract::Contract,
) -> Result<Vec<i64>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let windows = &contract.axes["krx"];
    let regular = windows.iter().find(|w| w.code == "regular").context("KRX regular window missing")?;
    let closing = windows.iter().find(|w| w.code == "closing_auction").context("KRX closing print missing")?;
    let mut labels = BTreeSet::new();
    let mut unverified = Vec::new();
    let mut verified = Vec::with_capacity(rows.len());
    for mut row in rows.drain(..) {
        let clock = (row.ts + crate::util::KST_OFFSET_SECS).rem_euclid(86400);
        if normalize_venue(venue) == "krx" && clock % 60 == 0
            && (regular.start..regular.end).contains(&clock)
        {
            row.ts += 60;
        } else if normalize_venue(venue) != "krx" || clock != closing.start {
            unverified.push(row.ts);
            continue;
        }
        anyhow::ensure!(labels.insert(row.ts),
            "KIS minute normalization collision: distinct raw labels map to {}", row.ts);
        verified.push(row);
    }
    *rows = verified;
    Ok(unverified)
}

/// Transport is still one gateway request per reservation. No downgrade retry:
/// an old gateway can reject wide/minute pages without silently truncating them.
pub(super) async fn fetch(
    state: &EngineState,
    task: &UpdateTask,
    cursor: &Cursor,
    admission: Option<&crate::weekend_period_queue::PeriodAdmission>,
) -> Result<Pending> {
    let kis_wait = std::time::Instant::now();
    let response =
        request_page(&state.gateway_internal_url, task, cursor, admission, false).await;
    super::leg_timing(|timing| timing.add_kis_wait(kis_wait.elapsed()));
    let (status, envelope) = response?;
    let raw_save = std::time::Instant::now();
    let root = state.data_root.clone();
    let task_owned = task.clone();
    let cursor_owned = cursor.clone();
    let pending = tokio::task::spawn_blocking(move || {
        prepare_page_inner(
            &root,
            &task_owned,
            &cursor_owned,
            status,
            &envelope,
            Some(&root),
        )
    })
    .await
    .map_err(|error| anyhow::anyhow!("kis_prepare_page_blocking_failed: {error}"))?;
    super::leg_timing(|timing| timing.add_raw_save(raw_save.elapsed()));
    pending
}

async fn save_progress_timed(state: &EngineState, progress: &UpdateProgress) -> Result<()> {
    let started = std::time::Instant::now();
    let result = save_update_progress_async(&state.data_root, progress).await;
    super::leg_timing(|timing| timing.add_coordinate_write(started.elapsed()));
    result
}

// Only public response metadata is retained. Never serialize reqwest errors,
// request headers, URLs, or arbitrary provider message/body strings.
#[derive(Clone, Debug, Serialize, thiserror::Error)]
#[error("KIS page {classification} status={http_status:?} retry_after_seconds={}", .retry_after.as_deref().unwrap_or(""))]
pub(super) struct PageFetchFailure {
    classification: String,
    http_status: Option<u16>,
    retry_after: Option<String>,
    body_sha256: Option<String>,
    provider: Value,
}
impl PageFetchFailure {
    pub(super) fn new(class: &str, status: Option<u16>, retry: Option<&str>, body: Option<&[u8]>) -> Self {
        let retry_after = retry.filter(|s| !s.is_empty() && s.len() <= 64
            && (s.bytes().all(|b| b.is_ascii_digit()) || chrono::DateTime::parse_from_rfc2822(s).is_ok()))
            .map(str::to_owned);
        let mut provider = serde_json::json!({});
        if let Some(v) = body.and_then(|b| serde_json::from_slice::<Value>(b).ok()) {
            // Gateway wraps errors in the standard {code,message,details} envelope;
            // keep the bare top-level shape for older gateways and mocks.
            let p = if v["details"]["page_failure"].is_object() { &v["details"]["page_failure"] } else { &v["page_failure"] };
            if let Some(n) = p["http_status"].as_u64().filter(|n| (100..=599).contains(n)) {
                provider["http_status"] = n.into();
            }
            for (key, max, allowed) in [("msg_cd", 16, false), ("body_sha256", 64, true)] {
                if let Some(v) = p[key].as_str().filter(|s| !s.is_empty() && s.len() <= max
                    && s.bytes().all(|b| if allowed { b.is_ascii_hexdigit() } else { b.is_ascii_uppercase() || b.is_ascii_digit() })) {
                    provider[key] = v.into();
                }
            }
            if let Some(v) = p["classification"].as_str().filter(|s| matches!(*s, "http" | "broker" | "parse" | "transport_or_read")) {
                provider["classification"] = v.into();
            }
        }
        Self { classification: class.into(), http_status: status, retry_after,
            body_sha256: body.map(crate::candle_csv::sha), provider }
    }
}

pub(super) async fn request_page(
    gateway_url: &str,
    task: &UpdateTask,
    cursor: &Cursor,
    admission: Option<&crate::weekend_period_queue::PeriodAdmission>,
    preserve_failure: bool,
) -> Result<(u16, Value)> {
    cursor.check_period_bounds(&task.period)?;
    let query = cursor.query(&task.venue, &task.period);
    let (family, code) = if task.venue == "index/krx" {
        ("domestic-index", crate::candle_ingestion_fetch::kis_index_code(&task.code)?)
    } else { ("domestic-equity", task.code.as_str()) };
    let url = format!("{}/internal/candle-ingestion/{family}/{code}", gateway_url.trim_end_matches('/'));
    let mut request = PAGE_HTTP
        .get(url)
        .query(&query)
        .timeout(std::time::Duration::from_secs(30));
    if let Some(a) = admission {
        request = request
            .header("X-MTD-Execution-Window-Start", a.window.start_utc)
            .header("X-MTD-Execution-Window-End", a.window.end_utc);
    }
    if preserve_failure {
        request = request.header("X-MTD-Page-Failure-Evidence", "1");
    }
    let response = request.send().await.map_err(|error| {
        if preserve_failure { anyhow::Error::from(PageFetchFailure::new("transport", None, None, None)) }
        else { anyhow::Error::from(error).context("KIS page gateway transport") }
    })?;
    let status = response.status();
    let retry = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !preserve_failure {
        let body = response.text().await?;
        anyhow::ensure!(status.is_success(), "KIS page status={} body={} retry_after_seconds={}",
            status.as_u16(), body.chars().take(200).collect::<String>(), retry);
        return Ok((status.as_u16(), serde_json::from_str(&body)?));
    }
    let body = response.bytes().await
        .map_err(|_| PageFetchFailure::new("read", Some(status.as_u16()), Some(&retry), None))?;
    if !status.is_success() {
        return Err(PageFetchFailure::new("http", Some(status.as_u16()), Some(&retry), Some(&body)).into());
    }
    let envelope = serde_json::from_slice(&body)
        .map_err(|_| PageFetchFailure::new("parse", Some(status.as_u16()), Some(&retry), Some(&body)))?;
    Ok((status.as_u16(), envelope))
}

#[cfg(test)]
pub(super) fn prepare_page(
    proof_root: &str,
    task: &UpdateTask,
    cursor: &Cursor,
    status: u16,
    envelope: &Value,
) -> Result<Pending> {
    // Legacy U10 runs replay their pinned policy, without operational side effects.
    prepare_page_inner(proof_root, task, cursor, status, envelope, None)
}

pub(super) fn prepare_page_inner(
    proof_root: &str, task: &UpdateTask, cursor: &Cursor, status: u16,
    envelope: &Value, operational_root: Option<&str>,
) -> Result<Pending> {
    cursor.check_period_bounds(&task.period)?;
    let query = cursor.query(&task.venue, &task.period);
    let raw = envelope["raw_response"]
        .as_str()
        .context("KIS page missing raw_response")?;
    let hash = crate::candle_csv::sha(raw.as_bytes());
    anyhow::ensure!(
        envelope["response_sha256"].as_str() == Some(hash.as_str()),
        "KIS page response hash mismatch"
    );
    // Preserve the original response even when parsing or label validation fails.
    let tr = if task.venue == "index/krx" {
        "FHKUP03500100"
    } else if task.period == "1m" {
        "FHKST03010230"
    } else {
        "FHKST03010100"
    };
    let request_evidence =
        serde_json::json!({"core_query": query, "gateway_request": envelope["request"]});
    let mut proof = ProviderProof {
        provider: "kis".into(),
        endpoint_tr: tr.into(),
        request_date_start: cursor.date(cursor.window_start),
        request_date_end: cursor.date(cursor.inner_end),
        request_hash: crate::candle_csv::sha(serde_json::to_string(&request_evidence)?.as_bytes()),
        response_hash: hash.clone(),
        raw_response: raw.into(),
        response_at: Utc::now().to_rfc3339(),
        http_status: status,
        cursor_before: serde_json::to_string(cursor)?,
        cursor_after: serde_json::to_string(cursor)?,
        provider_message: "page received; validation pending".into(),
        end_proof: None,
        ..Default::default()
    };
    let pre_document =
        crate::candle_ingestion::persist_provider_proof(proof_root, "kis-page", &mut proof)?;
    let payload: Value = serde_json::from_str(raw)?;
    anyhow::ensure!(
        payload["rt_cd"].as_str() == Some("0"),
        "KIS raw provider response is not successful"
    );
    let count = payload["output2"]
        .as_array()
        .context("KIS page output2 missing")?
        .len();
    let classified = if let Some(root)=operational_root.filter(|_|task.venue!="index/krx") {
        Some(classify_stock_page(
            root,
            "kis-page",
            task,
            cursor,
            &mut proof,
            false,
            (root == proof_root).then_some(pre_document.as_str()),
        )?)
    } else { None };
    let mut rows = if let Some(page) = &classified { page.rows.clone() }
        else { parse_task_rows(task, &payload, cursor)? };
    anyhow::ensure!(!classified.as_ref().is_some_and(|p| p.unknown_date),
        "provider_row_date_unknown: original cursor range unverified");
    let oldest = classified.as_ref().and_then(|p| p.oldest()).or_else(|| rows.first().map(|r|r.ts));
    let mut next = cursor.clone();
    // KH-0 measured roughly one year, not an exact per-symbol boundary. No
    // production retention proof is asserted from that approximate observation.
    let previous_date = cursor.unit == 60
        && count > 0
        && payload["output2"].as_array().unwrap().iter().all(|r| {
            r["stck_bsop_date"]
                .as_str()
                .is_some_and(|d| d < cursor.date(cursor.window_start).as_str())
        });
    let reason = next.advance(
        &task.period,
        if previous_date { 0 } else { count },
        oldest,
        None,
    );
    let held = if task.period == "1m" && classified.is_none() {
        normalize_minute_storage(&mut rows, &task.venue)?
    } else { classified.as_ref().map(|p|p.held_labels.clone()).unwrap_or_default() };
    next.label_unverified |= !held.is_empty();
    let reason = if !held.is_empty() {
        format!("{reason}; label_unverified: 라벨 미확인 보류 {}/{}/{} date={} raw_ts={held:?}; P8 원문 대조 필요",
            task.venue, task.code, task.period, cursor.date(cursor.window_start))
    } else { reason.to_string() };
    proof.cursor_after = serde_json::to_string(&next)?;
    proof.provider_message = reason.clone();
    proof.end_proof = Some(EndProof::SinglePageContract);
    let document =
        crate::candle_ingestion::persist_provider_proof_with_existing_raw(
            proof_root,
            "kis-page",
            &mut proof,
            false,
        )?;
    Ok(Pending {
        provider: proof,
        page: PageProof {
            request: request_evidence,
            response_hash: hash,
            provider_document_id: document,
            reason,
            cursor_before: cursor.clone(),
            cursor_after: next,
        },
    })
}

pub(super) fn classify_stock_page(root: &str, request_id: &str, task: &UpdateTask, cursor: &Cursor,
    proof: &mut ProviderProof, replay_page: bool,
    pre_persisted_document_id: Option<&str>) -> Result<crate::provider_bad_rows::ingestion::Page> {
    use crate::provider_bad_rows::ingestion::{classify_with_key_persisted, Coordinate};
    let minute_contract = if task.period == "1m" {
        Some(crate::calendar_contract::Contract::load_shared()?)
    } else {
        None
    };
    classify_with_key_persisted(root, request_id, &Coordinate {market:"kr",venue:&task.venue,
        session:kis_market_code(&task.venue),symbol:&task.code,period:&task.period},
        None, proof, Some((cursor.window_start,cursor.inner_end)), |ts| {
            if task.period != "1m" { return Ok(Some(ts)); }
            let mut row = vec![Candle::new(ts,1.,1.,1.,1.,0.)];
            normalize_minute_storage_with_contract(
                &mut row,
                &task.venue,
                minute_contract.as_ref().expect("1m contract loaded"),
            )?;
            Ok(row.first().map(|r|r.ts))
        }, Utc::now(), replay_page, pre_persisted_document_id)
}
pub(crate) fn settle_request(root:&str,request:&crate::candle_ingestion::IngestionRequest,proof:&mut ProviderProof)->Result<()> {
    let cursor:Cursor=serde_json::from_str(&proof.cursor_before)?;
    let task=UpdateTask{venue:request.key.market.clone(),code:request.key.symbol.clone(),period:request.key.timeframe.clone(),key:request.request_id.clone(),catch_up:None};
    let page=classify_stock_page(root,&request.request_id,&task,&cursor,proof,true,None)?;
    crate::provider_bad_rows::settlement::normal_stored(root,&page.labels,&request.request_id,&task.period,Utc::now())
}

/// BT #147: refresh only the suffix after the last stored bar. W/M/Y require a
/// prior full-range RangeComplete proof (per-coordinate marker or completed
/// period_reset receiving) before earlier windows may be skipped; they start a
/// few closed buckets before the last stored bucket so adjusted-price changes
/// can still be compared. 1m starts on the last stored KST date. Empty and
/// period_reset-receiving coordinates keep the full planned range.
fn daily_cursor_start(
    root: &str,
    task: &UpdateTask,
    target: &str,
    receiving: bool,
    period_verified: bool,
) -> Option<String> {
    if receiving || !matches!(task.period.as_str(), "W" | "M" | "Y" | "1m") {
        return None;
    }
    if matches!(task.period.as_str(), "W" | "M" | "Y") && !period_verified {
        return None;
    }
    let last = read_candles_tail(root, &task.venue, &task.period, &task.code, 1)
        .and_then(|rows| rows.last().copied())
        .or_else(|| {
            read_candles(root, &task.venue, &task.period, &task.code)
                .last()
                .copied()
        })?;
    let at = DateTime::from_timestamp(last.ts, 0)?;
    let last_date = if task.period == "1m" {
        at.with_timezone(&crate::util::kst_offset()).date_naive()
    } else {
        at.date_naive()
    };
    let target_date = parse_target_date(target)?;
    if task.period == "1m" {
        Some(last_date.min(target_date).format("%Y%m%d").to_string())
    } else {
        super::period_completion::incremental_period_start(&task.period, last_date, target_date)
            .map(|start_date| start_date.format("%Y%m%d").to_string())
    }
}

pub(super) async fn collect(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    now: DateTime<Utc>,
    progress: &mut UpdateProgress,
    require_target: bool,
) -> Result<UpdateProviderSuccess> {
    let timing = super::LEG_TIMING
        .try_with(Clone::clone)
        .unwrap_or_else(|_| Arc::new(super::LegTiming::default()));
    let result = super::LEG_TIMING
        .scope(timing.clone(), async {
            collect_inner(state, task, target, now, progress, require_target).await
        })
        .await;
    super::emit_leg_timing(task, &timing, require_target);
    result
}

async fn collect_inner(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    now: DateTime<Utc>,
    progress: &mut UpdateProgress,
    require_target: bool,
) -> Result<UpdateProviderSuccess> {
    anyhow::ensure!(
        task.code.len() == 6 && task.code.bytes().all(|b| b.is_ascii_alphanumeric()),
        "invalid domestic equity code: expected six ASCII alphanumeric characters"
    );
    anyhow::ensure!(
        matches!(task.period.as_str(), "D" | "W" | "M" | "Y" | "1m"),
        "fallback_unsupported"
    );
    anyhow::ensure!(
        task.period != "1m" || matches!(normalize_venue(&task.venue), "krx" | "nxt"),
        "fallback_unsupported"
    );
    if is_parked_minute_venue(&task.venue, &task.period) {
        anyhow::bail!(
            "label_unverified: nxt:1m parked/unsupported until P8 minute label contract is verified ({})",
            task.key
        );
    }
    let permit_wait = std::time::Instant::now();
    let _permit = runtime_write_after_contention(&state.data_root).await?;
    super::leg_timing(|timing| timing.add_lock_slot_wait(permit_wait.elapsed()));
    let period_plan = if task.catch_up.is_none()
        && matches!(task.period.as_str(), "W" | "M" | "Y")
        && matches!(normalize_venue(&task.venue), "krx" | "nxt" | "unified")
    {
        let root = state.data_root.clone();
        let venue = task.venue.clone();
        let code = task.code.clone();
        let period = task.period.clone();
        let date = parse_target_date(target).context("invalid target")?;
        tokio::task::spawn_blocking(move || {
            PeriodCompletion::for_coordinate(&root, &venue, &code, &period, date, now)
        })
        .await
        .map_err(|error| anyhow::anyhow!("kis_period_plan_blocking_failed: {error}"))??
    } else {
        task.catch_up.clone()
    };
    let plan = period_plan.as_ref();
    let (coordinate, receiving, period_verified) = {
        let root = state.data_root.clone();
        let venue = task.venue.clone();
        let code = task.code.clone();
        let period = task.period.clone();
        tokio::task::spawn_blocking(move || -> Result<(String, bool, bool)> {
            let coordinate = crate::candle_wal::coordinate(
                &root,
                &csv_path(&root, &venue, &period, &code),
            )?;
            let receiving = super::period_reset::receiving(&root, &coordinate)?;
            let period_verified =
                super::period_completion::is_full_history_verified(&root, &coordinate, &period)?;
            Ok((coordinate, receiving, period_verified))
        })
        .await
        .map_err(|error| anyhow::anyhow!("kis_period_state_blocking_failed: {error}"))??
    };
    let id = coordinate_id(progress, task);
    if progress.coordinates[&id].kis_pages.is_none() {
        let start = plan.map(|p| p.start.replace('-', "")).unwrap_or_else(|| {
            if task.period == "1m" {
                minute_update_window_start_at(now, target)
            } else {
                update_request_start_at(&task.period, now, target)
            }
        });
        let end = plan.map(|p| p.end.replace('-', "")).unwrap_or_else(|| {
            now.with_timezone(&crate::util::kst_offset())
                .format("%Y%m%d")
                .to_string()
        });
        let (start, end) = if plan.is_some() {
            (start, end)
        } else {
            kis_request_range(&task.period, &start, &end, target)
        };
        let start = if require_target {
            let root = state.data_root.clone();
            let task_owned = task.clone();
            let target_owned = target.to_owned();
            tokio::task::spawn_blocking(move || {
                daily_cursor_start(
                    &root,
                    &task_owned,
                    &target_owned,
                    receiving,
                    period_verified,
                )
            })
            .await
            .map_err(|error| anyhow::anyhow!("kis_daily_cursor_blocking_failed: {error}"))?
            .unwrap_or(start)
        } else {
            start
        };
        progress.coordinates.get_mut(&id).unwrap().kis_pages =
            Some(Journal::new(&task.period, &start, &end)?);
        save_progress_timed(state, progress).await?;
    }
    progress
        .coordinates
        .get_mut(&id)
        .unwrap()
        .kis_pages
        .as_mut()
        .unwrap()
        .start_run();
    let cursor = &progress.coordinates[&id].kis_pages.as_ref().unwrap().cursor;
    let admission = domestic_period_admission(
        state,
        &task.venue,
        &task.code,
        &task.period,
        &update_bucket_id(target, &task.period),
        target,
        &cursor.date(cursor.start),
        &cursor.date(cursor.end),
        "kis_fallback",
        Some(crate::weekend_period_queue::WeekendTransportCapability {
            signed_start_end_window: true,
        }),
    )
    .await?;
    let result = collect_pages(
        state,
        task,
        target,
        plan,
        progress,
        admission.as_ref(),
        require_target,
        now,
    )
    .await;
    if let Err(error) = &result {
        // BT #147 r3: an overlap basis violation invalidates the full-range
        // verification marker so the next update walks the whole history again
        // (or an operator reset/reimport rebuilds it) instead of repeating the
        // same short failure every day.
        let root = state.data_root.clone();
        let coordinate_owned = coordinate.clone();
        let period = task.period.clone();
        let message = format!("{error:#}");
        tokio::task::spawn_blocking(move || {
            super::period_completion::invalidate_verified_on_basis_mismatch(
                &root,
                &coordinate_owned,
                &period,
                &anyhow::anyhow!(message),
            );
        })
        .await
        .map_err(|error| anyhow::anyhow!("kis_verify_invalidation_blocking_failed: {error}"))?;
    }
    if let Some(a) = admission {
        if result.is_ok() {
            a.complete(Utc::now().timestamp())?;
        } else {
            let _ = a.retry(Utc::now().timestamp(), "kis_page_failed");
        }
    }
    // Campaign/manual executors record their own failures. Backfill has no
    // executor, so preserve the same scale hold and alert before returning.
    if !require_target {
        if let Err(error) = &result {
            if error.to_string().contains("basis_mismatch") {
                let error = classify_attempt_error(UpdateProvider::Kis, anyhow!("{error:#}"));
                materialize_failure(
                    progress,
                    task,
                    UpdateFailureObservation {
                        root: &state.data_root,
                        provider: UpdateProvider::Kis,
                        attempt: 1,
                        error: &error,
                        execution_state: UpdateExecutionState::Settled,
                        next_retry_at: None,
                        now: &now.to_rfc3339(),
                    },
                );
                save_progress_timed(state, progress).await?;
            }
        }
    }
    result
}

/// Pages merged per commit by the backfill (BT #121). Each KIS page used to
/// rewrite the whole series (CSV, WAL, ledger generation); sixteen pages share one
/// merge while every page keeps its own durable raw file and proof.
const KIS_MERGE_BATCH_PAGES: usize = 16;

/// A fetched page after hash check and classification. `proof` carries the raw
/// response for the provenance capture.
pub(super) struct LoadedPage {
    pub(super) rows: Vec<Candle>,
    pub(super) labels: Vec<crate::provider_bad_rows::ingestion::Label>,
    pub(super) proof: ProviderProof,
}

/// Verify one durable page against its raw file and classify it. The first
/// processing of a fetched page and the crash replay of a staged page both run
/// this exact code. It may add the `label_unverified` mark to `pending`.
pub(super) fn load_pending_page(
    data_root: &str,
    task: &UpdateTask,
    pending: &mut Pending,
) -> Result<LoadedPage> {
    let raw = std::fs::read_to_string(
        Path::new(data_root).join(&pending.provider.raw_response_ref),
    )?;
    anyhow::ensure!(
        crate::candle_csv::sha(raw.as_bytes()) == pending.page.response_hash,
        "KIS pending raw hash mismatch"
    );
    // The journal keeps only the raw ref; reuse the already-persisted proof
    // document when present, otherwise classify's proof persistence verifies the bytes.
    pending.provider.raw_response = raw.clone();
    let pre_persisted_document_id = if pending.page.provider_document_id.is_empty() {
        None
    } else {
        let stage = if pending.provider.rows_written == 0 {
            "pre"
        } else {
            "post"
        };
        let proof_path = Path::new(data_root)
            .join("candle-ingestion/provider-proofs")
            .join(format!(
                "kis-page-{}-{}-{}.json",
                pending.page.response_hash, stage, pending.page.provider_document_id
            ));
        proof_path
            .exists()
            .then(|| pending.page.provider_document_id.clone())
    };
    let classified = classify_stock_page(
        data_root,
        "kis-page",
        task,
        &pending.page.cursor_before,
        &mut pending.provider,
        true,
        pre_persisted_document_id.as_deref(),
    )?;
    anyhow::ensure!(!classified.unknown_date, "provider_row_date_unknown: pending range unverified");
    let rows = classified.rows;
    let cursor = &pending.page.cursor_before;
    if task.period == "1m" {
        let held = classified.held_labels;
        if !held.is_empty() {
            pending.page.cursor_after.label_unverified = true;
            if !pending.page.reason.contains("label_unverified") {
                pending.page.reason.push_str(&format!("; label_unverified: 라벨 미확인 보류 {} date={} raw_ts={held:?}", task.key, cursor.date(cursor.window_start)));
            }
        }
    }
    let mut proof = pending.provider.clone();
    proof.raw_response = raw;
    Ok(LoadedPage { rows, labels: classified.labels, proof })
}

async fn load_pending_page_async(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    require_target: bool,
    pending: &mut Pending,
) -> Result<LoadedPage> {
    let data_root = state.data_root.clone();
    let task_owned = task.clone();
    let mut updated = pending.clone();
    let (loaded, updated) = tokio::task::spawn_blocking(move || -> Result<(LoadedPage, Pending)> {
        let loaded = load_pending_page(
            &data_root,
            &task_owned,
            &mut updated,
        )?;
        Ok((loaded, updated))
    })
    .await
    .map_err(|error| anyhow::anyhow!("kis_load_pending_page_blocking_failed: {error}"))??;
    // HALT-1 task-local check stays on the Tokio task where provider_scope is
    // active; a blocking thread has no access to that task-local.
    let bad_target = parse_target_date(target).is_some_and(|d| loaded.labels.iter().any(|l|
        l.bad_item_id.is_some() && DateTime::from_timestamp(l.raw_timestamp,0).is_some_and(|t|t.date_naive()==d)));
    let cursor = &pending.page.cursor_before;
    if require_target
        && task.period == "D"
        && parse_target_date(target).is_some_and(|date| {
            let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            ts >= cursor.window_start && ts <= cursor.inner_end
        })
        && halt::missing_target(&loaded.rows, target)
        && !bad_target
    {
        anyhow::bail!("ls_no_data_without_proof: KIS primary target absent before merge");
    }
    *pending = updated;
    Ok(loaded)
}

async fn normal_stored_async(
    root: &str,
    labels: &[crate::provider_bad_rows::ingestion::Label],
    request: &str,
    period: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let root = root.to_owned();
    let labels = labels.to_vec();
    let request = request.to_owned();
    let period = period.to_owned();
    tokio::task::spawn_blocking(move || {
        crate::provider_bad_rows::settlement::normal_stored(
            &root, &labels, &request, &period, now,
        )
    })
    .await
    .map_err(|error| anyhow::anyhow!("provider_bad_rows_settlement_blocking_failed: {error}"))?
}

/// One merge for `rows`, with every page's proof captured under one scope.
/// Retries only this immutable data's storage on typed generation contention,
/// never fetch or cursor/budget accounting; the writer keeps its WAL recovery.
async fn commit_rows(
    state: &EngineState,
    task: &UpdateTask,
    rows: &[Candle],
    proofs: &[ProviderProof],
    intent: &str,
) -> Result<usize> {
    let started = std::time::Instant::now();
    let result = commit_rows_inner(state, task, rows, proofs, intent).await;
    super::leg_timing(|timing| timing.add_merge_wal(started.elapsed()));
    result
}

async fn commit_rows_inner(
    state: &EngineState,
    task: &UpdateTask,
    rows: &[Candle],
    proofs: &[ProviderProof],
    intent: &str,
) -> Result<usize> {
    for delay in GENERATION_BUSY_RETRY_MS.iter().copied().map(Some).chain(std::iter::once(None)) {
        let result = crate::candle_provenance::scope(async {
            for proof in proofs {
                crate::candle_provenance::capture(proof.clone());
            }
            super::with_collection_scope(
                intent.to_string(),
                merge_write_kis(&state.data_root, &task.venue, &task.period, &task.code, rows),
            )
            .await
        })
        .await;
        match result {
            // `merge_runtime_with_precommit_retry` already owns the bounded
            // pre-commit retry budget. Do not nest this outer page retry around
            // an error that has exhausted that budget (product retry bound).
            Err(error) if delay.is_some()
                && crate::candle_store::common_engine::is_generation_busy_error(&error)
                && !crate::candle_wal::is_pre_commit_generation_busy(&error) => {
                tokio::time::sleep(std::time::Duration::from_millis(
                    delay.unwrap_or_default(),
                )).await;
            }
            result => return result,
        }
    }
    unreachable!("the final retry iteration always returns")
}

/// Merge every staged page of the journal and only then record the pages as
/// stored. `loaded` is the in-memory classification aligned with `staged`; any
/// mismatch (restart) rebuilds it from the durable raw files.
async fn flush_staged(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    progress: &mut UpdateProgress,
    id: &str,
    loaded: &mut Vec<Option<LoadedPage>>,
) -> Result<usize> {
    let staged = progress.coordinates[id].kis_pages.as_ref().unwrap().staged.clone();
    if staged.is_empty() {
        loaded.clear();
        return Ok(0);
    }
    if loaded.len() != staged.len() || loaded.iter().any(Option::is_none) {
        loaded.clear();
        for pending in &staged {
            let mut pending = pending.clone();
            loaded.push(Some(load_pending_page_async(state, task, target, false, &mut pending).await?));
        }
    }
    let pages: Vec<(&Pending, &LoadedPage)> = staged
        .iter()
        .zip(loaded.iter().map(|p| p.as_ref().unwrap()))
        .filter(|(_, page)| !page.rows.is_empty())
        .collect();
    let mut stored = 0;
    if !pages.is_empty() {
        let mut merged: Vec<Candle> = pages.iter().flat_map(|(_, page)| page.rows.iter().copied()).collect();
        merged.sort_by_key(|row| row.ts);
        // Pages may repeat an inclusive boundary timestamp. Identical repeats
        // collapse; a repeat with different values keeps the page-by-page merge
        // so the writer's own conflict rules decide, exactly as before batching.
        let conflict = merged.windows(2).any(|w| w[0].ts == w[1].ts && w[0] != w[1]);
        if conflict {
            for (pending, page) in &pages {
                let intent = format!("kh1:{}", pending.page.provider_document_id);
                stored += commit_rows(state, task, &page.rows, std::slice::from_ref(&page.proof), &intent).await?;
            }
        } else {
            merged.dedup_by_key(|row| row.ts);
            let proofs: Vec<ProviderProof> = pages.iter().map(|(_, page)| page.proof.clone()).collect();
            let intent = if pages.len() == 1 {
                format!("kh1:{}", pages[0].0.page.provider_document_id)
            } else {
                let joined = pages
                    .iter()
                    .map(|(pending, _)| pending.page.provider_document_id.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                format!("kh1:batch:{}", crate::candle_csv::sha(joined.as_bytes()))
            };
            stored += commit_rows(state, task, &merged, &proofs, &intent).await?;
        }
        for (_, page) in &pages {
            normal_stored_async(
                &state.data_root,
                &page.labels,
                "kis-page",
                &task.period,
                Utc::now(),
            )
            .await?;
        }
    }
    let journal = progress.coordinates.get_mut(id).unwrap().kis_pages.as_mut().unwrap();
    journal.pages.extend(staged.into_iter().map(|pending| pending.page));
    journal.staged.clear();
    loaded.clear();
    save_progress_timed(state, progress).await?;
    Ok(stored)
}

#[allow(clippy::too_many_arguments)]
async fn collect_pages(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    plan: Option<&PeriodCompletion>,
    progress: &mut UpdateProgress,
    admission: Option<&crate::weekend_period_queue::PeriodAdmission>,
    require_target: bool,
    now: DateTime<Utc>,
) -> Result<UpdateProviderSuccess> {
    let result = collect_pages_inner(state, task, target, plan, progress, admission, require_target, now).await;
    if result.is_err()
        && progress
            .coordinates
            .get(&coordinate_id(progress, task))
            .and_then(|coordinate| coordinate.kis_pages.as_ref())
            .is_some_and(|journal| !journal.staged.is_empty() && !journal.cursor.finished())
    {
        // Leaving early (cap, shutdown, paused leg, provider error) must not
        // strand fetched rows. A failed flush stays durable in `staged` and is
        // replayed by the next run; the original error is the one reported.
        // A finished walk already attempted its single batched merge.
        let id = coordinate_id(progress, task);
        let mut loaded = Vec::new();
        if let Err(error) = flush_staged(state, task, target, progress, &id, &mut loaded).await {
            tracing::warn!(coordinate = %task.key, error = %format!("{error:#}"), "KIS staged pages remain for replay");
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn collect_pages_inner(
    state: &EngineState,
    task: &UpdateTask,
    target: &str,
    plan: Option<&PeriodCompletion>,
    progress: &mut UpdateProgress,
    admission: Option<&crate::weekend_period_queue::PeriodAdmission>,
    require_target: bool,
    _now: DateTime<Utc>,
 ) -> Result<UpdateProviderSuccess> {
    let plan_owned = plan.cloned();
    let plan = plan_owned.as_ref();
    let id = coordinate_id(progress, task);
    // BT #147 B: stage every page of a leg and merge once when the leg ends.
    // Backfill keeps its bounded 16-page flush; regular updates merge once.
    let batched = require_target || matches!(task.period.as_str(), "1m" | "D");
    let mut loaded: Vec<Option<LoadedPage>> = Vec::new();
    let send_admitted = || {
        task.period != "1m" || (kr_minute_leg_admitted(&state.data_root, &task.venue, &task.code, &task.period)
            && !collection_gate::paused(&state.data_root)
            && !collection_gate::is_shutting_down(&state.data_root))
    };
    let mut stored = 0;
    loop {
        let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
        if !journal.staged.is_empty()
            && ((!require_target && journal.staged.len() >= KIS_MERGE_BATCH_PAGES)
                || journal.cursor.finished()
                || journal.cursor.termination == Some(Termination::NoProgress))
        {
            stored += flush_staged(state, task, target, progress, &id, &mut loaded).await?;
        }
        let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
        journal.cursor.check_period_bounds(&task.period)?;
        if let Some(pending) = &journal.pending {
            pending.page.cursor_before.check_period_bounds(&task.period)?;
            pending.page.cursor_after.check_period_bounds(&task.period)?;
        }
        if journal.cursor.finished() {
            break;
        }
        if journal.cursor.termination == Some(Termination::NoProgress) {
            anyhow::bail!("no_progress: KIS page cursor");
        }
        let mut pending_persisted = true;
        if journal.pending.is_none() {
            // Every period (not only 1m) stops sending new pages on SIGTERM;
            // this precedes the 1m admission test so a shutdown never reads as
            // a not-admitted leg.
            if collection_gate::is_shutting_down(&state.data_root) {
                return Err(collection_gate::ShuttingDown.into());
            }
            if !send_admitted() {
                return Err(MinuteCollectionUnavailable.into());
            }
            let cap_reason = if journal.calls >= journal.call_cap {
                Some("calls")
            } else if progress.coordinates[&id].kis_physical_calls >= COORDINATE_CAP {
                Some("physical_calls")
            } else if Utc::now().timestamp() >= journal.deadline_utc {
                Some("deadline")
            } else if execution_calls(progress) >= EXECUTION_CAP {
                Some("execution_calls")
            } else {
                None
            };
            if let Some(cap_reason) = cap_reason {
                let journal = progress
                    .coordinates
                    .get_mut(&id)
                    .unwrap()
                    .kis_pages
                    .as_mut()
                    .unwrap();
                journal.cursor.cap();
                journal.cap_reason = Some(cap_reason.to_string());
                save_progress_timed(state, progress).await?;
                anyhow::bail!("KIS page cap_reached: range incomplete ({cap_reason})");
            }
            let coordinate = progress.coordinates.get_mut(&id).unwrap();
            coordinate.kis_physical_calls += 1;
            let journal = coordinate.kis_pages.as_mut().unwrap();
            journal.calls += 1;
            journal.cursor.termination = None;
            let cursor = journal.cursor.clone();
            // Durable reservation precedes send. Crash/transport errors consume
            // the reservation; no restart refunds an uncertain physical call.
            if let Err(error) = save_progress_timed(state, progress).await {
                if error.to_string().contains("cap_reached") {
                    let coordinate = progress.coordinates.get_mut(&id).unwrap();
                    coordinate.kis_physical_calls -= 1;
                    let journal = coordinate.kis_pages.as_mut().unwrap();
                    journal.calls -= 1;
                    journal.cursor.cap();
                    journal.cap_reason = Some("execution_calls".into());
                    save_progress_timed(state, progress).await?;
                }
                return Err(error);
            }
            if collection_gate::is_shutting_down(&state.data_root) || !send_admitted() {
                let coordinate = progress.coordinates.get_mut(&id).unwrap();
                coordinate.kis_physical_calls -= 1;
                coordinate.kis_pages.as_mut().unwrap().calls -= 1;
                save_progress_timed(state, progress).await?;
                if collection_gate::is_shutting_down(&state.data_root) {
                    return Err(collection_gate::ShuttingDown.into());
                }
                return Err(MinuteCollectionUnavailable.into());
            }
            super::leg_timing(|timing| timing.inc_calls());
            let pending = fetch(state, task, &cursor, admission).await?;
            progress
                .coordinates
                .get_mut(&id)
                .unwrap()
                .kis_pages
                .as_mut()
                .unwrap()
                .pending = Some(pending);
            if !batched {
                save_progress_timed(state, progress).await?;
            } else {
                // Batched legs persist the staged cursor advance below in one
                // write instead of saving the pending state and then immediately
                // saving again; a load failure still persists the pending page.
                pending_persisted = false;
            }
        }
        let mut pending = progress.coordinates[&id]
            .kis_pages
            .as_ref()
            .unwrap()
            .pending
            .clone()
            .unwrap();
        let page = match load_pending_page_async(state, task, target, require_target, &mut pending).await {
            Ok(page) => page,
            Err(error) => {
                if !pending_persisted {
                    save_progress_timed(state, progress).await?;
                }
                return Err(error);
            }
        };
        if batched {
            // The raw response is already durable and the cursor advance is
            // recorded here, so a crash replays this page from disk without a
            // provider call; a regular leg's pages join one end-of-leg merge.
            let journal = progress.coordinates.get_mut(&id).unwrap().kis_pages.as_mut().unwrap();
            journal.cursor = pending.page.cursor_after.clone();
            journal.staged.push(pending);
            journal.pending = None;
            if loaded.len() + 1 != journal.staged.len() {
                loaded.clear();
                loaded.resize_with(journal.staged.len() - 1, || None);
            }
            loaded.push(Some(page));
            save_progress_timed(state, progress).await?;
            continue;
        }
        if !page.rows.is_empty() {
            // Each page has its own provenance capture and commit identity. A
            // merge-before-checkpoint crash replays this same immutable page.
            let intent = format!("kh1:{}", pending.page.provider_document_id);
            stored += commit_rows(state, task, &page.rows, std::slice::from_ref(&page.proof), &intent).await?;
            normal_stored_async(
                &state.data_root,
                &page.labels,
                "kis-page",
                &task.period,
                Utc::now(),
            )
            .await?;
        }
        let journal = progress
            .coordinates
            .get_mut(&id)
            .unwrap()
            .kis_pages
            .as_mut()
            .unwrap();
        journal.cursor = pending.page.cursor_after.clone();
        journal.pages.push(pending.page);
        journal.pending = None;
        save_progress_timed(state, progress).await?;
    }
    anyhow::ensure!(
        !progress.coordinates[&id].kis_pages.as_ref().unwrap().cursor.label_unverified,
        "label_unverified: 라벨 미확인 보류 {}; page proofs retain dates/raw timestamps; P8 required", task.key
    );
    // API range traversal does not assert that a target traded or is stored.
    let persisted_rows = crate::candle_csv::read_async(csv_path(
        &state.data_root,
        &task.venue,
        &task.period,
        &task.code,
    ))
    .await?;
    let candles: Vec<_> = persisted_rows.iter().map(|r| r.candle).collect();
    let coordinate = {
        let root = state.data_root.clone();
        let venue = task.venue.clone();
        let period = task.period.clone();
        let code = task.code.clone();
        tokio::task::spawn_blocking(move || {
            crate::candle_wal::coordinate(&root, &csv_path(&root, &venue, &period, &code))
        })
        .await
        .map_err(|error| anyhow::anyhow!("kis_coordinate_blocking_failed: {error}"))??
    };
    let full_start = plan.map_or(FLOOR_DATE.to_string(), |p| p.start.replace('-', ""));
    let expected = Cursor::new(&task.period, &full_start, &target.replace('-', ""))?;
    let (journal_start, journal_end, receiving_done) = {
        let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
        (
            journal.cursor.start,
            journal.cursor.end,
            journal.cursor.finished() && journal.cursor.start <= expected.start,
        )
    };
    // BT #150: complete reception clears the receiving marker even when the
    // provider leaves an uncovered gap, before the gap early return settles the
    // coordinate as incomplete.
    if receiving_done {
        let parts: Vec<&str> = coordinate.split('/').collect();
        let mut delta = UpdateProgress {
            basis_markers: progress.basis_markers.clone(),
            ..Default::default()
        };
        if parts.len() == 4
            && parts[0] == "candle-store"
            && matches!(parts[1], "krx" | "nxt" | "unified")
        {
            let venue = parts[1];
            let period = parts[2];
            let symbol = parts[3].trim_end_matches(".csv");
            for (key, state) in progress.coordinates.iter().filter(|(_, state)| {
                state.venue == venue && state.symbol == symbol && state.timeframe == period
            }) {
                delta.coordinates.insert(key.clone(), state.clone());
            }
        }
        let root = state.data_root.clone();
        let coordinate_owned = coordinate.clone();
        let delta = tokio::task::spawn_blocking(move || -> Result<UpdateProgress> {
            super::period_reset::finish_receiving_progress(
                &root,
                &coordinate_owned,
                &mut delta,
            )?;
            Ok(delta)
        })
        .await
        .map_err(|error| anyhow::anyhow!("kis_finish_receiving_blocking_failed: {error}"))??;
        for (key, updated) in &delta.coordinates {
            if let Some(current) = progress.coordinates.get_mut(key) {
                current.basis_change = updated.basis_change.clone();
                current.last_error_class = updated.last_error_class.clone();
                current.last_error = updated.last_error.clone();
            }
        }
        progress.basis_markers = delta.basis_markers;
    }
    let gaps = {
        let root = state.data_root.clone();
        let venue = task.venue.clone();
        let code = task.code.clone();
        let period = task.period.clone();
        tokio::task::spawn_blocking(move || {
            crate::provider_bad_rows::ingestion::gaps(
                &root,
                "kr",
                &venue,
                &code,
                &period,
                Some((journal_start, journal_end)),
            )
        })
        .await
        .map_err(|error| anyhow::anyhow!("provider_bad_rows_gaps_blocking_failed: {error}"))??
    };
    if gaps.unhandled+gaps.excluded>0 {
        return Ok(UpdateProviderSuccess::ProviderGap{rows:stored,proof_ids:gaps.item_ids,unhandled:gaps.unhandled,excluded:gaps.excluded});
    }
    anyhow::ensure!(!require_target || plan.is_none() || stored > 0, "ls_no_data_without_proof: empty period response");
    let daily_stored = if require_target && task.period == "D" {
        let root = state.data_root.clone();
        let task_owned = task.clone();
        let target_owned = target.to_owned();
        tokio::task::spawn_blocking(move || {
            stored_target_row(&root, &task_owned, &target_owned)
        })
        .await
        .map_err(|error| anyhow::anyhow!("stored_target_row_blocking_failed: {error}"))?
    } else {
        true
    };
    let plan_stored = if require_target && plan.is_some() {
        let root = state.data_root.clone();
        let task_owned = task.clone();
        let plan_owned = plan.cloned().expect("plan checked above");
        tokio::task::spawn_blocking(move || plan_owned.stored(&root, &task_owned))
            .await
            .map_err(|error| anyhow::anyhow!("period_plan_stored_blocking_failed: {error}"))?
    } else {
        true
    };
    if require_target
        && (task.period == "1m"
            && !minute_target_covered(
                &candles,
                parse_target_date(target).context("invalid minute target")?,
            )
            || task.period == "D"
                && (halt::missing_target(&candles, target) || !daily_stored)
            || !plan_stored)
    {
        anyhow::bail!("ls_no_data_without_proof: target_date_missing");
    }
    if require_target && matches!(task.period.as_str(), "W" | "M" | "Y") {
        let verified = {
            let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
            if journal.cursor.termination == Some(Termination::RangeComplete)
                && journal.cursor.start <= expected.start
                && !journal.pages.is_empty()
            {
                let proof_ids: Vec<&str> = journal
                    .pages
                    .iter()
                    .map(|page| page.provider_document_id.as_str())
                    .collect();
                let last = proof_ids.last().copied().unwrap_or("").to_owned();
                let proof_sha = crate::candle_csv::sha(proof_ids.join(",").as_bytes());
                Some((
                    journal.cursor.date(journal.cursor.start),
                    last,
                    proof_sha,
                ))
            } else {
                None
            }
        };
        if let Some((start_date, last, proof_sha)) = verified {
            let root = state.data_root.clone();
            let coordinate_owned = coordinate.clone();
            let period = task.period.clone();
            let end = target.replace('-', "");
            tokio::task::spawn_blocking(move || {
                super::period_completion::record_verified(
                    &root,
                    &coordinate_owned,
                    &period,
                    &start_date,
                    &end,
                    &last,
                    &proof_sha,
                )
            })
            .await
            .map_err(|error| anyhow::anyhow!("period_verified_blocking_failed: {error}"))??;
        }
    }
    let proof_ids = persisted_rows
        .iter()
        .filter(|r| !r.proof_id.is_empty() && parallel_update::row_in_target(r, task, target))
        .map(|r| r.proof_id.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(UpdateProviderSuccess::Complete {
        rows: stored,
        proof_ids,
    })
}

pub(super) fn execution_calls(progress: &UpdateProgress) -> u64 {
    progress
        .coordinates
        .values()
        .map(|c| u64::from(c.kis_physical_calls))
        .sum()
}

#[cfg(test)]
mod tests;

/// Track E uses the same bounded KIS page cursor and provenance as the updater.
pub(crate) async fn fetch_queue(
    state: &EngineState,
    request: &crate::candle_ingestion::IngestionRequest,
) -> std::result::Result<
    crate::candle_ingestion::FetchOutcome<crate::candle_ingestion::FetchedSeed>,
    crate::candle_ingestion::FetchError,
> {
    use crate::candle_ingestion::{FetchOutcome, FetchedSeed};
    // dispatch_next durably increments attempt before each page, including
    // failures. Checkpoint restart/recovery never refunds this conservative
    // coordinate budget, so calendar gaps cannot buy the same page forever.
    if request.attempt > COORDINATE_CAP {
        return Err(anyhow!(
            "kis_queue_cap_reached: {}:{}:{}; dispatch attempt {} exceeds {}; range incomplete",
            request.key.market, request.key.symbol, request.key.timeframe,
            request.attempt, COORDINATE_CAP
        ).into());
    }
    let venue = match request.key.market.as_str() {
        "krx" | "J" => "krx",
        "nxt" | "NX" => "nxt",
        "unified" | "UN" => "unified",
        _ => return Err(anyhow!("unsupported domestic market").into()),
    };
    if !matches!(request.key.timeframe.as_str(), "D" | "W" | "M" | "Y" | "1m") {
        return Err(anyhow!("KIS direct period unsupported").into());
    }
    if is_parked_minute_venue(venue, &request.key.timeframe) {
        return Err(anyhow!(
            "label_unverified: nxt:1m parked/unsupported until P8 minute label contract is verified ({}:{}:{})",
            venue,
            request.key.symbol,
            request.key.timeframe
        )
        .into());
    }
    let task = UpdateTask {
        venue: venue.into(),
        code: request.key.symbol.clone(),
        period: request.key.timeframe.clone(),
        key: format!("{}:{}:{}", venue, request.key.symbol, request.key.timeframe),
        catch_up: None,
    };
    let (mut start, end) = crate::candle_ingestion_fetch::equity_request_dates(
        request,
        crate::candle_ingestion_fetch::MarketClock::Kst,
    );
    let coordinate = crate::candle_wal::coordinate(&state.data_root, &csv_path(&state.data_root, venue, &task.period, &task.code))?;
    if super::period_reset::receiving(&state.data_root, &coordinate)?
        && request.required_start_ts.is_none()
    {
        start = FLOOR_DATE.into();
    }
    let cursor = if request.checkpoint.cursor.is_empty() {
        Cursor::new(&task.period, &start, &end)?
    } else {
        serde_json::from_str(&request.checkpoint.cursor).map_err(anyhow::Error::from)?
    };
    if cursor.finished() && cursor.label_unverified {
        return Err(anyhow!("label_unverified: 라벨 미확인 보류 {}", task.key).into());
    }
    let admission = domestic_period_admission(
        state,
        venue,
        &task.code,
        &task.period,
        &update_bucket_id(&end, &task.period),
        &end,
        &start,
        &end,
        "kis_queue",
        Some(crate::weekend_period_queue::WeekendTransportCapability {
            signed_start_end_window: true,
        }),
    )
    .await?;
    state.candle_ingestion.reserve_badrow_call(&request.request_id,Utc::now())?;
    let mut pending = fetch(state, &task, &cursor, admission.as_ref()).await?;
    let classified = classify_stock_page(&state.data_root, &request.request_id, &task,
        &cursor, &mut pending.provider, true, None)?;
    if classified.unknown_date {
        return Err(anyhow!("provider_row_date_unknown: request range unverified").into());
    }
    if venue == "krx" && matches!(task.period.as_str(), "W" | "M") {
        crate::provider_bad_rows::ingestion::stage_labels(&state.data_root,&request.request_id,&classified.labels)?;
    }
    let candles = classified.rows;
    let rows = FetchedSeed {
        rows: candles,
        skipped_rows: vec![],
        repaired_rows: vec![],
        raw_rows: vec![],
        resolved_symbol: task.code,
    };
    let next = pending.page.cursor_after;
    if next.finished() && !next.label_unverified {
        if let Some(a) = admission {
            a.complete(Utc::now().timestamp())?;
        }
        let end_proof = EndProof::RequestedRangeCovered {
            required_start_date: cursor.date(cursor.start),
            oldest_page_date: cursor.date(cursor.start),
        };
        Ok(FetchOutcome::Complete {
            rows,
            proof: pending.provider,
            end_proof,
        })
    } else {
        if next.finished() && next.label_unverified {
            pending.provider.provider_message = format!("label_unverified: range traversal complete; 라벨 미확인 보류 {}; retained page proofs contain held dates/raw timestamps", task.key);
        } else if next.termination.is_some() {
            return Err(anyhow!("KIS queue cursor did not progress").into());
        }
        Ok(FetchOutcome::Partial {
            rows,
            proof: pending.provider,
            resume_cursor: serde_json::to_string(&next).map_err(anyhow::Error::from)?,
            cause: pending.page.reason,
        })
    }
}
