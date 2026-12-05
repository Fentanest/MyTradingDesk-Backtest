//! SEC listings synchronization using WTS's persistent egress rate protocol.
//! One replacement publishes both validated listings as a single snapshot.

use super::storage;
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, TimeDelta, Utc};
use reqwest::{header, Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

const STATE_NAME: &str = "sec-egress-rate-state.json";
const LOCK_NAME: &str = ".sec-egress-rate.lock";
const RECOVERY_NAME: &str = "sec-outbound-state.json";
const SNAPSHOT_NAME: &str = "sec-ticker-snapshot.json";
const EXCHANGE_NAME: &str = "company_tickers_exchange.json";
const FUNDS_NAME: &str = "company_tickers_mf.json";
const SEC_FILES: &str = "https://www.sec.gov/files/";
const REQUEST_TIMEOUT: f64 = 25.0;
/// WTS refuses to cache a partial ticker map below this complete row count
/// (`us_sec.py:45, 886-894, 916-920, 1316-1328`).
const MIN_EXCHANGE_ROWS: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecSyncOutcome {
    DisabledNoUserAgent,
    Updated,
}

impl SecSyncOutcome {
    pub fn diagnostic(self) -> &'static str {
        match self {
            Self::DisabledNoUserAgent => "sec_cik_sync: disabled_no_user_agent",
            Self::Updated => "sec_cik_sync: updated",
        }
    }
}

#[derive(Debug)]
pub(crate) struct SecRateBackoff {
    pub retry_after_seconds: f64,
}

impl std::fmt::Display for SecRateBackoff {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "SEC persistent egress backoff is active ({}s)",
            self.retry_after_seconds
        )
    }
}

impl std::error::Error for SecRateBackoff {}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SecTickerSnapshot {
    #[serde(rename = "company_tickers_exchange.json")]
    pub exchange: Value,
    #[serde(rename = "company_tickers_mf.json")]
    pub funds: Value,
}

impl SecTickerSnapshot {
    pub fn load(directory: &Path) -> Result<Self> {
        let snapshot: Self = serde_json::from_slice(&fs::read(directory.join(SNAPSHOT_NAME))?)?;
        snapshot.validate()?;
        Ok(snapshot)
    }

    fn validate(&self) -> Result<()> {
        validate_exchange_listing(&self.exchange)?;
        validate_funds_listing(&self.funds)
    }
}

fn listing<'a>(
    payload: &'a Value,
    required: &[&str],
) -> Result<(&'a Vec<Value>, &'a Vec<Value>)> {
    let fields = payload["fields"]
        .as_array()
        .context("SEC listing fields missing")?;
    let rows = payload["data"]
        .as_array()
        .context("SEC listing data missing")?;
    ensure!(
        required
            .iter()
            .all(|field| fields.iter().any(|value| value.as_str() == Some(field)))
            && !rows.is_empty()
            && rows
                .iter()
                .all(|row| row.as_array().is_some_and(|row| row.len() == fields.len())),
        "invalid SEC listing schema"
    );
    Ok((fields, rows))
}

fn column(fields: &[Value], name: &str) -> usize {
    fields
        .iter()
        .position(|value| value.as_str() == Some(name))
        .expect("required SEC listing field")
}

fn numeric(value: &Value) -> bool {
    match value {
        // WTS drops a falsy 0 (`row[c] or ""`) and `"-1".isdigit()` is false.
        Value::Number(number) => {
            number.as_i64().is_some_and(|value| value > 0)
                || number.as_u64().is_some_and(|value| value > 0)
        }
        Value::String(text) => {
            let text = text.trim();
            !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
        }
        _ => false,
    }
}

fn nonblank(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !text.trim().is_empty(),
        _ => true,
    }
}

/// Python `str.strip()` also removes the ASCII information separators
/// `\x1c`-`\x1f`, which Rust's Unicode `str::trim` keeps. WTS uses
/// `str(row[t] or "").strip().upper()` (`us_sec.py:1233`), so match its set.
fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&character)
}

/// WTS keeps a normalized ticker key (`str(t or "").strip().upper()`), so only
/// a non-empty string is accepted here; non-strings fail closed.
fn ticker_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(|text| text.trim_matches(python_whitespace))
        .filter(|text| !text.is_empty())
        .map(str::to_uppercase)
}

/// WTS completeness rule: rows with a positive numeric cik and non-blank
/// string ticker are collected into a map keyed by the uppercased ticker, and
/// a refresh below 5,000 distinct keys is rejected as partial (`us_sec.py:886-894,
/// 1216-1247, 1316-1328`).
fn validate_exchange_listing(payload: &Value) -> Result<()> {
    let (fields, rows) = listing(payload, &["cik", "ticker", "exchange"])?;
    let (cik, ticker) = (column(fields, "cik"), column(fields, "ticker"));
    let tickers: HashSet<String> = rows
        .iter()
        .filter_map(|row| row.as_array())
        .filter(|row| numeric(&row[cik]))
        .filter_map(|row| ticker_text(&row[ticker]))
        .collect();
    ensure!(
        tickers.len() >= MIN_EXCHANGE_ROWS,
        "SEC exchange listing is incomplete: {} valid tickers (< {MIN_EXCHANGE_ROWS})",
        tickers.len()
    );
    Ok(())
}

/// The fund listing has no WTS completeness rule, so only row validity is
/// enforced (cik numeric, seriesId/classId S/C + 9 digits, non-blank symbol).
fn validate_funds_listing(payload: &Value) -> Result<()> {
    let (fields, rows) = listing(payload, &["cik", "seriesId", "classId", "symbol"])?;
    let (cik, series, class, symbol) = (
        column(fields, "cik"),
        column(fields, "seriesId"),
        column(fields, "classId"),
        column(fields, "symbol"),
    );
    ensure!(
        rows.iter().all(|row| row.as_array().is_some_and(|row| {
            numeric(&row[cik])
                && coded(&row[series], 'S')
                && coded(&row[class], 'C')
                && nonblank(&row[symbol])
        })),
        "invalid SEC fund listing row"
    );
    Ok(())
}

fn coded(value: &Value, prefix: char) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 10
            && text.starts_with(prefix)
            && text[1..].bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// data_root defaults the shared rate-state location. snapshot_directory is
/// caller-owned and independent of the shared WTS diagnostics directory.
pub(crate) async fn sync(data_root: &Path, snapshot_directory: &Path) -> Result<SecSyncOutcome> {
    sync_from(data_root, snapshot_directory, &Url::parse(SEC_FILES)?).await
}

async fn sync_from(
    data_root: &Path,
    snapshot_directory: &Path,
    files: &Url,
) -> Result<SecSyncOutcome> {
    let Some(user_agent) = configured_user_agent()? else {
        return Ok(SecSyncOutcome::DisabledNoUserAgent);
    };
    let client = Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs_f64(REQUEST_TIMEOUT))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?;
    let gate = RateGate::configured(data_root)?;
    let lock = gate.state_path.with_file_name(LOCK_NAME);
    let gid = gate.gid;
    // flock may wait for WTS in another process. Avoid blocking Tokio workers.
    let _lock = tokio::task::spawn_blocking(move || storage::lock_exclusive(&lock, gid)).await??;
    let exchange = gate.get(&client, files.join(EXCHANGE_NAME)?).await?;
    let funds = gate.get(&client, files.join(FUNDS_NAME)?).await?;
    let snapshot = SecTickerSnapshot { exchange, funds };
    snapshot.validate()?;
    let path = snapshot_directory.join(SNAPSHOT_NAME);
    crate::backfill_util::create_parent(&path)?;
    storage::publish(&path, &serde_json::to_vec(&snapshot)?, gate.gid)?;
    Ok(SecSyncOutcome::Updated)
}

fn configured_user_agent() -> Result<Option<header::HeaderValue>> {
    let raw = match env::var("SEC_API_USER_AGENT") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(env::VarError::NotUnicode(_)) => bail!("invalid SEC_API_USER_AGENT encoding"),
    };
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    static CONTACT: std::sync::LazyLock<regex_automata::meta::Regex> =
        std::sync::LazyLock::new(|| {
            regex_automata::meta::Regex::new(r"[^\s@]+@[^\s@]+\.[^\s@]+")
                .expect("fixed SEC contact pattern")
        });
    let lowered = value.to_lowercase();
    ensure!(
        !["mozilla/", "chrome/", "safari/", "firefox/"]
            .iter()
            .any(|marker| lowered.contains(marker))
            && CONTACT.is_match(value),
        "SEC_API_USER_AGENT must identify the automated client and include a contact email"
    );
    Ok(Some(header::HeaderValue::from_str(value).map_err(
        |_| anyhow::anyhow!("invalid SEC_API_USER_AGENT header"),
    )?))
}

struct RateGate {
    state_path: PathBuf,
    recovery_path: PathBuf,
    interval: f64,
    gid: Option<libc::gid_t>,
}

impl RateGate {
    fn configured(data_root: &Path) -> Result<Self> {
        let root = env::var_os("SEC_EGRESS_DIAGNOSTICS_ROOT")
            .filter(|path| !path.is_empty())
            .map_or_else(|| data_root.join("diagnostics"), PathBuf::from);
        let interval = env::var("SEC_REQUEST_MIN_INTERVAL_SECONDS")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map_or(Ok(1.1_f64), |value| value.trim().parse())
            .context("SEC_REQUEST_MIN_INTERVAL_SECONDS must be numeric")?;
        ensure!(
            interval.is_finite() && interval >= 1.0,
            "SEC_REQUEST_MIN_INTERVAL_SECONDS must be at least 1.0"
        );
        let gid = env::var("SEC_RECOVERY_FILE_GID")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().parse())
            .transpose()
            .context("SEC_RECOVERY_FILE_GID must be a non-negative gid")?;
        Ok(Self {
            state_path: root.join(STATE_NAME),
            recovery_path: root.join(RECOVERY_NAME),
            interval,
            gid,
        })
    }

    /// WTS `_sec_recovery_admission`/`sec_cooldown_anchor` (`us_sec.py:195-300`).
    /// A missing file permits sending; a damaged file, an unreadable/naive
    /// timestamp, or `recovery_probe_required` (absent defaults to true) keeps
    /// outbound closed until WTS' isolated recovery probe succeeds.
    fn ensure_recovery_clear(&self) -> Result<()> {
        let bytes = match fs::read(&self.recovery_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(error)
                    .context("SEC outbound recovery state is unreadable; outbound remains closed")
            }
        };
        let Value::Object(state) = serde_json::from_slice(&bytes)
            .context("SEC outbound recovery state is invalid; outbound remains closed")?
        else {
            bail!("SEC outbound recovery state is invalid; outbound remains closed");
        };
        // An invalidated test anchor is not a real SEC contact (`us_sec.py:231-242`).
        if state.get("record_type").and_then(Value::as_str) == Some("invalidated_test_anchor")
            || state.get("eligible") == Some(&Value::Bool(false))
            || state.get("eligible_for_cooldown") == Some(&Value::Bool(false))
        {
            return Ok(());
        }
        ensure!(
            state
                .get("last_sent_at_utc")
                .and_then(Value::as_str)
                .is_some_and(|raw| parse_timestamp(raw.trim()).is_some()),
            "SEC outbound recovery state has an invalid sent timestamp; outbound remains closed"
        );
        ensure!(
            !recovery_required(&state),
            "SEC outbound requires the isolated recovery probe; outbound remains closed"
        );
        Ok(())
    }

    /// WTS `_record_sec_outbound` (`us_sec.py:339-408`) persists the anchor on a
    /// real 403/429 send. It reads `sec-outbound-state.json` for admission, not
    /// the audit jsonl, so no audit line is written. Unknown fields survive.
    fn record_recovery_required(
        &self,
        status: StatusCode,
        started_at: DateTime<Utc>,
        host: &str,
        endpoint_class: &str,
    ) -> Result<()> {
        let mut state = fs::read(&self.recovery_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
            .unwrap_or_default();
        state.extend([
            ("record_type".into(), json!("sec_outbound_anchor")),
            ("eligible_for_cooldown".into(), json!(true)),
            ("last_sent_at_utc".into(), utc_string(started_at)),
            (
                "last_sent_at_kst".into(),
                json!(started_at
                    .with_timezone(&chrono_tz::Asia::Seoul)
                    .to_rfc3339_opts(SecondsFormat::Micros, false)),
            ),
            // The closest WTS equivalent: a normal, non-probe direct send.
            ("origin".into(), json!("direct")),
            ("host".into(), json!(host)),
            ("endpoint_class".into(), json!(endpoint_class)),
            ("status_code".into(), json!(status.as_u16())),
            ("result".into(), json!("http_error")),
            ("recovery_probe_required".into(), json!(true)),
            ("active_probe_origin".into(), Value::Null),
        ]);
        storage::publish(
            &self.recovery_path,
            &serde_json::to_vec(&state)?,
            self.gid,
        )
    }

    fn load(&self) -> Result<Map<String, Value>> {
        let bytes = match fs::read(&self.state_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Map::from_iter([
                    ("schema_version".into(), json!(1)),
                    ("failure_streak".into(), json!(0)),
                ]));
            }
            Err(error) => {
                return Err(error)
                    .context("SEC persistent rate state is unreadable; outbound remains closed")
            }
        };
        let state: Map<String, Value> = serde_json::from_slice(&bytes)
            .context("SEC persistent rate state is unreadable; outbound remains closed")?;
        ensure!(
            state.get("schema_version").and_then(Value::as_f64) == Some(1.0),
            "SEC persistent rate state schema is invalid; outbound remains closed"
        );
        for field in [
            "last_reserved_at_utc",
            "next_allowed_at_utc",
            "inflight_until_utc",
            "last_completed_at_utc",
            "backoff_until_utc",
        ] {
            if let Some(value) = state
                .get(field)
                .filter(|v| !v.is_null() && v.as_str() != Some(""))
            {
                ensure!(
                    value.as_str().and_then(parse_timestamp).is_some(),
                    "SEC persistent rate state has an invalid {field}; outbound remains closed"
                );
            }
        }
        Ok(state)
    }

    fn publish(&self, state: &Map<String, Value>) -> Result<()> {
        storage::publish(&self.state_path, &serde_json::to_vec(state)?, self.gid)
    }

    async fn reserve(&self) -> Result<()> {
        let mut state = self.load()?;
        let mut now = Utc::now();
        let backoff = ["inflight_until_utc", "backoff_until_utc"]
            .into_iter()
            .filter_map(|field| timestamp(&state, field))
            .max();
        if let Some(deadline) = backoff.filter(|deadline| *deadline > now) {
            return Err(SecRateBackoff {
                retry_after_seconds: (deadline - now).to_std()?.as_secs_f64(),
            }
            .into());
        }
        if let Some(next) = timestamp(&state, "next_allowed_at_utc").filter(|next| *next > now) {
            tokio::time::sleep((next - now).to_std()?).await;
            now = Utc::now().max(next);
        }
        state.insert("schema_version".into(), json!(1));
        state.insert("last_reserved_at_utc".into(), utc_string(now));
        state.insert(
            "next_allowed_at_utc".into(),
            utc_string(after_seconds(now, self.interval)?),
        );
        state.insert(
            "inflight_until_utc".into(),
            utc_string(after_seconds(now, REQUEST_TIMEOUT + self.interval)?),
        );
        state.insert(
            "configured_min_interval_seconds".into(),
            json!(self.interval),
        );
        self.publish(&state)
    }

    fn complete(
        &self,
        result: &str,
        status: Option<StatusCode>,
        retry_after: Option<&str>,
    ) -> Result<()> {
        let mut state = self.load()?;
        let now = Utc::now();
        let code = status.map(|status| status.as_u16());
        let class = match code {
            Some(403 | 429) => Some("throttle"),
            Some(500..) => Some("server"),
            None if result.starts_with("transport_error:") => Some("transport"),
            _ => None,
        };
        let streak = match class {
            Some(class)
                if state.get("last_failure_class").and_then(Value::as_str) == Some(class) =>
            {
                state.get("failure_streak").map_or(0, stored_streak) + 1
            }
            Some(_) => 1,
            None => 0,
        };
        let backoff_seconds = match class {
            Some("throttle") => 86_400.0_f64.max(retry_after_seconds(retry_after, now)),
            Some(_) => (5.0 * 2.0_f64.powi(streak - 1)).min(300.0),
            None => 0.0,
        };
        let backoff_until = if backoff_seconds > 0.0 {
            utc_string(after_seconds(now, backoff_seconds)?)
        } else {
            Value::Null
        };
        state.extend([
            ("schema_version".into(), json!(1)),
            ("last_completed_at_utc".into(), utc_string(now)),
            ("last_result".into(), json!(result)),
            ("last_status_code".into(), json!(code)),
            ("failure_streak".into(), json!(streak)),
            ("last_failure_class".into(), json!(class)),
            ("inflight_until_utc".into(), Value::Null),
            ("backoff_until_utc".into(), backoff_until),
        ]);
        self.publish(&state)
    }

    async fn get(&self, client: &Client, url: Url) -> Result<Value> {
        // Re-read the WTS recovery gate under the caller-held rate lock before
        // reserving, so a 403/429 seen by either client stops queued senders.
        self.ensure_recovery_clear()?;
        self.reserve().await?;
        let started_at = Utc::now();
        let host = url.host_str().unwrap_or("unknown").to_lowercase();
        let endpoint_class = if url.path().ends_with(EXCHANGE_NAME) {
            "ticker_map"
        } else {
            "other"
        };
        let response = async {
            let response = client.get(url).send().await?;
            let status = response.status();
            let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
            Ok::<_, reqwest::Error>((status, retry_after, response.bytes().await?))
        }
        .await;
        match response {
            Ok((status, retry_after, bytes)) => {
                self.complete(
                    if status.is_success() {
                        "http_ok"
                    } else {
                        "http_error"
                    },
                    Some(status),
                    retry_after.as_ref().and_then(|value| value.to_str().ok()),
                )?;
                if matches!(status, StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS) {
                    self.record_recovery_required(status, started_at, &host, endpoint_class)?;
                }
                ensure!(
                    status.is_success() && status != StatusCode::PARTIAL_CONTENT,
                    "SEC listing HTTP {status}"
                );
                serde_json::from_slice(&bytes).context("invalid SEC listing JSON")
            }
            Err(error) => {
                let result = if error.is_timeout() {
                    "transport_error:Timeout"
                } else if error.is_body() || error.is_decode() {
                    "transport_error:ChunkedEncodingError"
                } else {
                    "transport_error:ConnectionError"
                };
                self.complete(result, None, None)?;
                bail!("SEC listing {result}");
            }
        }
    }
}

fn recovery_required(state: &Map<String, Value>) -> bool {
    match state.get("recovery_probe_required") {
        None => true,
        Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn stored_streak(value: &Value) -> i32 {
    let n = match value {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse::<i64>().map_or(0.0, |n| n as f64),
        Value::Bool(true) => 1.0,
        _ => 0.0,
    };
    n.clamp(0.0, 32.0) as i32
}

fn timestamp(state: &Map<String, Value>, field: &str) -> Option<DateTime<Utc>> {
    state
        .get(field)
        .and_then(Value::as_str)
        .and_then(parse_timestamp)
}

fn parse_timestamp(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|time| time.to_utc())
}

fn utc_string(now: DateTime<Utc>) -> Value {
    json!(now.to_rfc3339_opts(SecondsFormat::Micros, false))
}

fn after_seconds(now: DateTime<Utc>, seconds: f64) -> Result<DateTime<Utc>> {
    let micros = (seconds * 1_000_000.0).round();
    ensure!(micros < i64::MAX as f64, "SEC rate deadline out of range");
    now.checked_add_signed(TimeDelta::microseconds(micros as i64))
        .context("SEC rate deadline out of range")
}

fn retry_after_seconds(header: Option<&str>, now: DateTime<Utc>) -> f64 {
    let raw = header.unwrap_or("").trim();
    if let Ok(seconds) = raw.parse::<f64>() {
        return if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
    }
    let target = DateTime::parse_from_rfc2822(raw)
        .map(|time| time.to_utc())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%A, %d-%b-%y %T GMT").map(|time| time.and_utc())
        })
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%a %b %e %T %Y").map(|time| time.and_utc())
        });
    target
        .ok()
        .and_then(|time| (time - now).to_std().ok())
        .map_or(0.0, |duration| duration.as_secs_f64())
}

#[cfg(test)]
#[path = "sec_sync/tests.rs"]
mod tests;
