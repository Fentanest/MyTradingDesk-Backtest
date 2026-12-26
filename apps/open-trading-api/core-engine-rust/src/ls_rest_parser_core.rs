//! Shared pure LS REST response parsers and continuation helpers (0-diff WTS + BT).
//!
//! No network, filesystem, or environment I/O lives in this module.

use anyhow::{anyhow, Result};
use serde_json::Value;

/// Overseas index query classification: 0=daily, 1=weekly, 2=monthly, 3=N-minute.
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

/// LS domestic chart period code: 2=daily 3=weekly 4=monthly 5=yearly.
pub(crate) fn ls_period_gubun(period: &str) -> &'static str {
    match period.to_ascii_uppercase().as_str() {
        "W" => "3",
        "M" => "4",
        "Y" => "5",
        _ => "2", // D / default
    }
}

/// YYYYMMDD -> Unix-second epoch at 00:00 UTC, matching the KIS daily candle basis.
pub(crate) fn parse_yyyymmdd(s: &str) -> i64 {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    chrono::NaiveDate::parse_from_str(s, "%Y%m%d")
        .ok()
        .and_then(|nd| nd.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc().timestamp())
        .unwrap_or(0)
}

pub(crate) fn num(row: &Value, key: &str) -> f64 {
    match row.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub(crate) fn text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Extract a trimmed string field from an optional OutBlock JSON object.
pub(crate) fn block_text(block: Option<&Value>, key: &str) -> String {
    block.map(|b| text(b, key)).unwrap_or_default()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum T8451MetadataState {
    Missing,
    Blank,
    Zero,
    Valid,
    Invalid,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct T8451MetadataField {
    pub state: T8451MetadataState,
    pub raw: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct T8451SessionMetadata {
    pub header_present: bool,
    pub krx_fm_s_time: T8451MetadataField,
    pub krx_fm_e_time: T8451MetadataField,
    pub krx_fm_dshmin: T8451MetadataField,
    pub krx_am_s_time: T8451MetadataField,
    pub krx_am_e_time: T8451MetadataField,
    pub krx_am_dshmin: T8451MetadataField,
}

/// Reads only the daily chart response header block metadata without mutating candle rows.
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
enum T8451MetadataKind {
    Hhmmss,
    Dshmin,
}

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

fn valid_hhmmss(raw: &str) -> bool {
    raw.len() == 6
        && raw.bytes().all(|byte| byte.is_ascii_digit())
        && raw[0..2].parse::<u8>().is_ok_and(|hour| hour <= 23)
        && raw[2..4].parse::<u8>().is_ok_and(|minute| minute <= 59)
        && raw[4..6].parse::<u8>().is_ok_and(|second| second <= 59)
}

/// Terminal pagination signal proving no further pages exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndSignal {
    /// Response header tr_cont=N.
    TrContN,
    /// Primary continuation cursor sentinel (all-9s, 6+ digits).
    CursorSentinel,
    /// Legacy ledger deserialization compatibility only.
    CursorEmpty,
    /// Legacy ledger deserialization compatibility only.
    CursorStalled,
    /// Zero-row page or genuine-empty broker response.
    NoData,
}

fn header_trimmed(headers: &reqwest::header::HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Read the trimmed tr_cont response header (empty if absent).
pub(crate) fn tr_cont_header(headers: &reqwest::header::HeaderMap) -> String {
    header_trimmed(headers, "tr_cont")
}

/// Read the trimmed tr_cont_key response header (empty if absent).
pub(crate) fn tr_cont_key_header(headers: &reqwest::header::HeaderMap) -> String {
    header_trimmed(headers, "tr_cont_key")
}

/// True when a primary continuation cursor is an all-9s sentinel (length >= 6).
pub(crate) fn cursor_is_sentinel(v: &str) -> bool {
    let t = v.trim();
    !t.is_empty() && t.len() >= 6 && t.bytes().all(|b| b == b'9')
}

/// Pure pagination continuation/termination check after receiving one page.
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

/// Fill market_open_local / market_close_local / timediff from an OutBlock once.
pub(crate) fn absorb_header(
    market_open_local: &mut String,
    market_close_local: &mut String,
    timediff: &mut String,
    payload: &Value,
    block: &str,
) {
    let ob = payload.get(block);
    if market_open_local.is_empty() {
        *market_open_local = block_text(ob, "s_time");
    }
    if market_close_local.is_empty() {
        *market_close_local = block_text(ob, "e_time");
    }
    if timediff.is_empty() {
        *timediff = block_text(ob, "timediff");
    }
}

pub type SourceSession = Option<&'static str>;

/// Overseas chart candle carrying both UTC epoch and raw ET wall-clock fields.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverseasCandle {
    pub ts: i64,
    pub local_date: String,
    pub local_time: String,
    pub trading_date: String,
    #[serde(deserialize_with = "deserialize_stored_session")]
    pub session: SourceSession,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub amount: f64,
}

fn deserialize_stored_session<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<&'static str>, D::Error> {
    use serde::Deserialize;
    let value = Option::<String>::deserialize(d)?;
    match value.as_deref() {
        None => Ok(None),
        Some("daytime") => Ok(Some("daytime")),
        Some("premarket") => Ok(Some("premarket")),
        Some("regular") => Ok(Some("regular")),
        Some("after") => Ok(Some("after")),
        Some("closed") => Ok(Some("closed")),
        _ => Err(serde::de::Error::custom("invalid stored source session")),
    }
}

/// Parse overseas minute OutBlock1 rows into raw (unrelabeled) OverseasCandles.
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

/// Count malformed or domain-invalid overseas minute rows against parsed output.
pub(crate) fn g3203_parse_errors(payload: &Value, rows: &[OverseasCandle]) -> usize {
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

/// Parse overseas daily/weekly/monthly/yearly OutBlock1 rows into OverseasCandles.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_yyyymmdd_validates_ascii_digits_and_calendar_date() {
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        assert_eq!(parse_yyyymmdd("20261224"), expected);
        // Non-ASCII 8-byte string must not panic on byte slicing.
        assert_eq!("가나다ab".len(), 11); // sanity check: 3*3+2
        assert_eq!(parse_yyyymmdd("가나다ab"), 0);
        // Exact 8-byte non-ASCII string (2*3 + 2 = 8 bytes): must not panic.
        assert_eq!("가나ab".len(), 8);
        assert_eq!(parse_yyyymmdd("가나ab"), 0);
        // Non-digit 8-byte ASCII must return 0 rather than falling back to 1970.
        assert_eq!(parse_yyyymmdd("XXXX0501"), 0);
        // Invalid calendar date must return 0.
        assert_eq!(parse_yyyymmdd("20260230"), 0);
    }
}
