//! Shared pure series-fetch, freshness, and strategy-name helpers (D578-XCORE-RUST-011).
//!
//! Byte-for-byte identical between WTS and BT.

use chrono::{DateTime, NaiveDate, Utc};

use crate::candle;
use crate::candle_time::normalize_signal_timeframe;

pub(crate) fn candle_cache_key(code: &str, signal_timeframe: &str) -> String {
    format!(
        "{}::{}",
        code.trim().to_uppercase(),
        normalize_signal_timeframe(signal_timeframe)
    )
}

/// N2 watch-bot cache boundary: every evaluation-owned equity series is scoped
/// to the user's selected session. Keeping this composition in one function
/// prevents readers (notably held-symbol correlation) from falling back to the
/// legacy unqualified preview key.
pub(crate) fn session_candle_cache_key(
    session: &str,
    code: &str,
    signal_timeframe: &str,
) -> String {
    let normalized = crate::session_evaluation::normalize_session_token(session)
        .unwrap_or_else(|| session.trim());
    let market = if matches!(normalized, "J" | "NX" | "UN") {
        "kr"
    } else if matches!(normalized, "daytime" | "premarket" | "regular" | "after") {
        "us"
    } else {
        "unknown"
    };
    let daily_or_longer = signal_timeframe_intraday_minutes(signal_timeframe).is_none();
    let axis = crate::session_evaluation::session_storage_axis(normalized, daily_or_longer)
        .unwrap_or("unavailable");
    format!(
        "{market}::{axis}::{normalized}::{}",
        candle_cache_key(code, signal_timeframe)
    )
}

pub(crate) fn signal_timeframe_intraday_minutes(signal_timeframe: &str) -> Option<u32> {
    match normalize_signal_timeframe(signal_timeframe).as_str() {
        "1m" => Some(1),
        "3m" => Some(3),
        "5m" => Some(5),
        "10m" => Some(10),
        "15m" => Some(15),
        "30m" => Some(30),
        "60m" => Some(60),
        "120m" => Some(120),
        "240m" => Some(240),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CandleBatchPolicy {
    pub(crate) revision: String,
    pub(crate) max_codes: usize,
    pub(crate) max_bars: usize,
    pub(crate) max_body_bytes: usize,
    pub(crate) max_response_bytes: usize,
    pub(crate) timeout_ms: u64,
    pub(crate) concurrency: usize,
}

pub(crate) fn validate_checked_batch_bars(
    bars: Vec<candle::Candle>,
    provenance: [Option<&str>; 4],
    observed_at: Option<&str>,
    newest_ts: Option<i64>,
) -> Result<Vec<candle::Candle>, String> {
    for value in provenance {
        if value.is_some_and(|text| text.trim().is_empty()) {
            return Err("batch_result_provenance_invalid".into());
        }
    }
    if observed_at.is_some_and(|value| chrono::DateTime::parse_from_rfc3339(value).is_err()) {
        return Err("batch_result_observed_at_invalid".into());
    }
    if newest_ts.is_some_and(|ts| bars.last().is_none_or(|bar| bar.ts != ts)) {
        return Err("batch_result_newest_ts_mismatch".into());
    }
    Ok(bars)
}

pub(crate) fn candle_batch_policy() -> Result<CandleBatchPolicy, String> {
    let raw = std::env::var("MARKET_CANDLE_BATCH_POLICY_JSON")
        .map_err(|_| "batch_capability_policy_unavailable".to_string())?;
    let policy: CandleBatchPolicy =
        serde_json::from_str(&raw).map_err(|_| "batch_capability_policy_invalid".to_string())?;
    validate_candle_batch_policy(&policy)?;
    Ok(policy)
}

pub(crate) fn validate_candle_batch_policy(policy: &CandleBatchPolicy) -> Result<(), String> {
    if policy.max_codes == 0
        || policy.max_codes > 200
        || policy.max_bars == 0
        || policy.max_bars > 1560
        || policy.max_body_bytes == 0
        || policy.max_body_bytes > 64 * 1024
        || policy.max_response_bytes < 4096
        || policy.max_response_bytes > 64 * 1024 * 1024
        || policy.timeout_ms < 10
        || policy.timeout_ms > 30_000
        || policy.concurrency == 0
        || policy.concurrency > 32
        || policy.revision.trim().is_empty()
    {
        return Err("batch_capability_policy_invalid".into());
    }
    Ok(())
}

pub(crate) fn batch_axis(session: &str) -> Result<(&'static str, String), String> {
    match session {
        "J" => Ok(("krx", "j".into())),
        "NX" => Ok(("nxt", "nx".into())),
        "UN" => Ok(("unified", "un".into())),
        "daytime" | "premarket" | "regular" | "after" => Ok(("us", session.into())),
        _ => Err(format!("unsupported batch session: {session}")),
    }
}

pub(crate) fn session_venue(session: &str) -> Result<&'static str, String> {
    match session {
        "J" => Ok("krx"),
        "NX" => Ok("nxt"),
        "UN" => Ok("unified"),
        "regular" | "premarket" | "after" | "daytime" => Ok("us"),
        _ => Err("candle_freshness: market_session unavailable".into()),
    }
}

pub(crate) fn trading_date(
    session: &str,
    now: DateTime<Utc>,
    intraday: bool,
) -> Result<NaiveDate, String> {
    let venue = session_venue(session)?;
    if venue == "us" {
        if intraday && session == "daytime" {
            NaiveDate::parse_from_str(
                &crate::us_session::at(now.timestamp()).trading_date,
                "%Y-%m-%d",
            )
            .map_err(|e| e.to_string())
        } else {
            Ok(now
                .with_timezone(&chrono_tz::America::New_York)
                .date_naive())
        }
    } else {
        Ok(now.with_timezone(&chrono_tz::Asia::Seoul).date_naive())
    }
}

pub(crate) fn sanitize_strategy_name(raw: &str) -> String {
    let mut normalized = String::new();
    let mut previous_was_separator = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_lowercase());
            previous_was_separator = false;
            continue;
        }
        if previous_was_separator {
            continue;
        }
        normalized.push('_');
        previous_was_separator = true;
    }
    let normalized = normalized.trim_matches('_').to_string();
    let mut sanitized = if normalized.is_empty() {
        "builder".to_string()
    } else {
        normalized
    };
    if sanitized
        .chars()
        .next()
        .map(|ch| ch.is_ascii_digit())
        .unwrap_or(false)
    {
        sanitized = format!("strategy_{sanitized}");
    }
    sanitized.chars().take(64).collect()
}
