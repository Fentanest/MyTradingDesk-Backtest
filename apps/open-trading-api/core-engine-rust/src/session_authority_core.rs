//! Shared session-authority wire shape and pure clock/window helpers.
//! Byte-identical in WTS and BT; market-specific evaluation stays per engine.
use crate::calendar_types::CalendarState;
use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Authority {
    pub schema_version: u8,
    pub market: String,
    pub exchange: String,
    pub state: String,
    pub reason: String,
    pub as_of: i64,
    pub valid_until: i64,
    pub active_session: Option<String>,
    pub trading_date: Option<String>,
    pub session_start_ts: Option<i64>,
    pub calendar_state: Option<CalendarState>,
    pub basis: Option<String>,
    pub slot_generation: Option<String>,
    pub calendar_generation: Option<String>,
    pub authority_generation: Option<String>,
    /// Display-only handoff for the session/calendar boundary that cut
    /// `valid_until`. Orders must never be promoted through this field: the
    /// client keeps the order authority fail-closed until a fresh server
    /// response arrives. Omitted when no boundary is within the 30s horizon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_authority: Option<Box<Authority>>,
}

#[allow(dead_code)]
impl Authority {
    pub(crate) fn empty(exchange: &str, at: i64, state: &str, reason: &str) -> Self {
        Self::empty_market("us", exchange, at, state, reason)
    }
    pub(crate) fn empty_market(
        market: &str,
        exchange: &str,
        at: i64,
        state: &str,
        reason: &str,
    ) -> Self {
        Self {
            schema_version: 1,
            market: market.into(),
            exchange: exchange.into(),
            state: state.into(),
            reason: reason.into(),
            as_of: at,
            valid_until: at.saturating_add(30),
            active_session: None,
            trading_date: None,
            session_start_ts: None,
            calendar_state: None,
            basis: None,
            slot_generation: None,
            calendar_generation: None,
            authority_generation: None,
            next_authority: None,
        }
    }
}

#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct AuthorityState {
    pub(crate) root: String,
    pub(crate) clock: fn() -> i64,
}

#[derive(Clone, Debug)]
pub(crate) struct Window {
    pub(crate) code: String,
    pub(crate) start: i64,
    pub(crate) end: i64,
}

pub(crate) fn local_epoch(date: NaiveDate, seconds: i64) -> Result<i64> {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let shifted = if days == 0 && seconds >= 0 {
        date
    } else {
        date.checked_add_signed(Duration::days(days))
            .context("boundary_overflow")?
    };
    crate::util::local_epoch(
        shifted,
        boundary_seconds(day_seconds)?,
        New_York,
    )
    .context("ambiguous_or_nonexistent_boundary")
}

fn boundary_seconds<T: TryFrom<i64>>(value: i64) -> Result<T> {
    T::try_from(value).map_err(|_| anyhow::anyhow!("boundary_overflow"))
}

pub(crate) fn session(code: &str) -> Result<&str> {
    match code {
        "daytime_previous" | "daytime_current" => Ok("daytime"),
        "premarket" | "regular" | "after" => Ok(code),
        _ => bail!("unknown_session_window"),
    }
}
