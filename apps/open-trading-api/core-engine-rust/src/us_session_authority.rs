//! N15 B1: one immutable live calendar/slot snapshot owns session identity.
//! Default-clock fallback after invalid evidence and mixing a fresh revision
//! into an old decision were rejected. This API has no broker or candle writer.
use crate::{
    calendar_contract::{clock_seconds, Contract},
    calendar_rules::validate_live_entry,
    data_integrity_ledger::{live_snapshot, CalendarState, MarketCalendarEntry},
    intraday_generation,
};
use anyhow::{bail, Context, Result};
#[cfg(test)]
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Duration, NaiveDate};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use serde_json::json;

// Consumed only by the test-preserved desk_context chain (validation-warning-baseline BT-P2-F5).
#[allow(dead_code)]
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
}
impl Authority {
    #[allow(dead_code)]
    pub(crate) fn empty(exchange: &str, at: i64, state: &str, reason: &str) -> Self {
        Self {
            schema_version: 1,
            market: "us".into(),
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
        }
    }
}
#[cfg(test)]
#[derive(Clone)]
struct AuthorityState {
    root: String,
    clock: fn() -> i64,
}
#[cfg(test)]
#[derive(Deserialize)]
struct AuthorityQuery {
    exchange: String,
}
#[cfg(test)]
fn routes_with_clock<S: Clone + Send + Sync + 'static>(
    root: String,
    clock: fn() -> i64,
) -> Router<S> {
    Router::new()
        .route("/api/overseas/session-authority", get(handler))
        .with_state(AuthorityState { root, clock })
}
#[cfg(test)]
async fn handler(
    State(state): State<AuthorityState>,
    Query(query): Query<AuthorityQuery>,
) -> impl IntoResponse {
    if !matches!(query.exchange.as_str(), "NAS" | "NYS" | "AMS") {
        return (
            StatusCode::BAD_REQUEST,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"state":"unavailable","reason":"unsupported_exchange"})),
        );
    }
    let at = (state.clock)();
    let exchange = query.exchange.clone();
    let answer =
        tokio::task::spawn_blocking(move || evaluate(&state.root, &query.exchange, at, || {}))
            .await
            .unwrap_or_else(|_| {
                Authority::empty(&exchange, at, "unavailable", "authority_task_failed")
            });
    (
        StatusCode::OK,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!(answer)),
    )
}
#[allow(dead_code)]
#[derive(Clone, Debug)]
struct Window {
    code: String,
    start: i64,
    end: i64,
}

/// N15 chart binding for one calendar-derived US session window.  The chart
/// route serializes these values into `desk_chart.windows`; consumers must not
/// reconstruct them from a browser clock.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub(crate) struct DeskSessionWindow {
    pub trading_date: String,
    pub session: String,
    pub session_start_ts: i64,
    pub end_ts: i64,
    pub calendar_generation: String,
    pub slot_generation: String,
}

/// Authority and requested-date windows produced from one immutable live
/// snapshot.  A caller receives no context when any requested calendar date is
/// unknown or the snapshot changes before publication.
#[derive(Clone, Debug)]
pub(crate) struct DeskAuthorityContext {
    pub authority: Authority,
    pub windows: Vec<DeskSessionWindow>,
    pub calendar_generation: String,
    pub slot_generation: String,
}
#[allow(dead_code)]
fn local_epoch(date: NaiveDate, seconds: i64) -> Result<i64> {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let shifted = if days == 0 && seconds >= 0 {
        date
    } else {
        date.checked_add_signed(Duration::days(days))
            .context("boundary_overflow")?
    };
    let seconds = u32::try_from(day_seconds).context("boundary_overflow")?;
    crate::util::local_epoch(shifted, seconds, New_York)
        .context("ambiguous_or_nonexistent_boundary")
}
#[allow(dead_code)]
fn session(code: &str) -> Result<&str> {
    match code {
        "daytime_previous" | "daytime_current" => Ok("daytime"),
        "premarket" | "regular" | "after" => Ok(code),
        _ => bail!("unknown_session_window"),
    }
}
#[allow(dead_code)]
fn unknown_import_window(
    contract: &Contract,
    entry: &MarketCalendarEntry,
    date: NaiveDate,
    at: i64,
) -> Result<bool> {
    if !entry.state.is_open() || entry.proof.kind != crate::official_calendar::import::IMPORT {
        return Ok(false);
    }
    let Some(p) = entry.proof.official.as_ref() else {
        return Ok(false);
    };
    let Some(unknown) = p.entry["projection"]["unverified_windows"].as_array() else {
        return Ok(false);
    };
    for w in contract.axes.get("us").context("missing_us_axis")? {
        if !unknown.iter().any(|v| v.as_str() == Some(&w.code)) {
            continue;
        }
        let mut start = w.start;
        if w.code == "after" {
            // A shortened regular session starts the unresolved after interval earlier.
            if let Some(regular) = entry.boundary_overrides.as_ref()
                .and_then(|b| b.windows.iter().find(|w| w.window_code == "regular"))
            {
                start = start.min(clock_seconds(&regular.end)?);
            }
        }
        if local_epoch(date, start)? <= at && at < local_epoch(date, w.end)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[allow(dead_code)]
fn windows(
    contract: &Contract,
    entry: &MarketCalendarEntry,
    date: NaiveDate,
) -> Result<Vec<Window>> {
    let defaults = contract.axes.get("us").context("missing_us_axis")?;
    let mut result = Vec::new();
    for d in defaults {
        let (start, end) = if let Some(o) = &entry.boundary_overrides {
            let Some(w) = o.windows.iter().find(|w| w.window_code == d.code) else {
                continue;
            };
            let offset = d.start.div_euclid(86400) * 86400;
            (
                clock_seconds(&w.start)? + offset,
                clock_seconds(&w.end)? + offset,
            )
        } else {
            (d.start, d.end)
        };
        if d.emission != "Continuous" {
            bail!("unsupported_us_emission");
        }
        result.push(Window {
            code: session(&d.code)?.into(),
            start: local_epoch(date, start)?,
            end: local_epoch(date, end)?,
        });
    }
    result.sort_by_key(|w| w.start);
    let mut joined: Vec<Window> = Vec::new();
    for w in result {
        if let Some(last) = joined.last_mut() {
            if w.start < last.end {
                bail!("overlapping_us_windows");
            }
            if last.end == w.start && last.code == w.code {
                last.end = w.end;
                continue;
            }
        }
        joined.push(w);
    }
    Ok(joined)
}
#[cfg(test)]
fn evaluate(root: &str, exchange: &str, at: i64, after_decision: impl FnOnce()) -> Authority {
    let mut answer = Authority::empty(exchange, at, "unknown", "calendar_unverified");
    let Some(instant) = DateTime::from_timestamp(at, 0) else {
        return Authority::empty(exchange, at, "unavailable", "invalid_clock");
    };
    // Candidate date comes from the existing timetable; it is not calendar proof.
    let candidate = crate::us_session::at(at).trading_date;
    let Ok(date) = NaiveDate::parse_from_str(&candidate, "%Y-%m-%d") else {
        return answer;
    };
    // The date changes at the contract's previous-day window start, not midnight.
    let snapshot = match live_snapshot::load(root) {
        Ok(s) => s,
        Err(_) => {
            return Authority::empty(exchange, at, "unavailable", "calendar_snapshot_unavailable")
        }
    };
    if let Some(d) = snapshot
        .contract
        .axes
        .get("us")
        .and_then(|v| v.iter().find(|w| w.code == "daytime_previous"))
    {
        if let Ok(boundary) = local_epoch(date, d.start + 86400) {
            if boundary > at {
                answer.valid_until = answer.valid_until.min(boundary);
            }
        }
    }
    let result = (|| -> Result<()> {
        let entry = snapshot.entry("us", "regular", &date.format("%Y%m%d").to_string())?;
        if entry.state == CalendarState::Unverified {
            answer.calendar_state = Some(CalendarState::Unverified);
            answer.basis = Some("unverified".into());
            return Ok(());
        }
        validate_live_entry(&snapshot.contract, &entry)?;
        if unknown_import_window(&snapshot.contract,&entry,date,at)? {
            answer.reason = "import_session_unverified".into();
            return Ok(());
        }
        let applied = windows(&snapshot.contract, &entry, date)?;
        for w in &applied {
            for edge in [w.start, w.end] {
                if edge > at {
                    answer.valid_until = answer.valid_until.min(edge);
                }
            }
        }
        let active = applied
            .iter()
            .find(|w| w.start <= instant.timestamp() && at < w.end);
        answer.state = if entry.state.is_open() && active.is_some() {
            "open"
        } else {
            "closed"
        }
        .into();
        answer.reason = if !entry.state.is_open() {
            "calendar_closed"
        } else if active.is_none() {
            "outside_session_window"
        } else {
            "active_session"
        }
        .into();
        answer.trading_date = Some(date.format("%Y-%m-%d").to_string());
        answer.calendar_state = Some(entry.state);
        answer.basis = Some(entry.state.basis().into());
        if answer.state == "open" {
            let w = active.context("active_window")?;
            answer.active_session = Some(w.code.clone());
            answer.session_start_ts = Some(w.start);
        }
        answer.slot_generation = Some(snapshot.contract.sha256.clone());
        answer.calendar_generation = Some(
            intraday_generation::hash(&json!([
                "n15-b1-calendar.v1",
                "us",
                "regular",
                entry.date,
                entry.state,
                entry.state.basis(),
                entry.source,
                entry.proof,
                entry.boundary_overrides,
                entry.holiday_observation
            ]))
            .map_err(anyhow::Error::msg)?,
        );
        answer.authority_generation = Some(
            intraday_generation::hash(&json!([
                "n15-b1-authority.v1",
                1,
                "us",
                "regular",
                answer.state,
                answer.trading_date,
                answer.active_session,
                answer.session_start_ts,
                answer.slot_generation,
                answer.calendar_generation,
                applied
                    .iter()
                    .map(|w| json!([w.code, w.start, w.end]))
                    .collect::<Vec<_>>()
            ]))
            .map_err(anyhow::Error::msg)?,
        );
        Ok(())
    })();
    if result.is_err() {
        // Invalid date evidence must not extend a boundary already established
        // by this still-current contract. Failure changes authority, not time.
        let deadline = answer.valid_until;
        answer = Authority::empty(exchange, at, "unknown", "calendar_evidence_invalid");
        answer.valid_until = deadline;
    }
    after_decision();
    if !snapshot.is_current().unwrap_or(false) {
        return Authority::empty(exchange, at, "unknown", "calendar_generation_changed");
    }
    if answer.slot_generation.is_none() {
        answer.slot_generation = Some(snapshot.contract.sha256.clone());
    }
    answer
}

/// Resolve current authority and all requested trading-date windows against
/// exactly one calendar/slot snapshot.  This is intentionally crate-private:
/// it is the bridge used by the additive N15 desk chart response, not a second
/// public calendar API.
pub(crate) fn desk_context(
    root: &str,
    exchange: &str,
    at: i64,
    trading_dates: &[String],
) -> Result<DeskAuthorityContext> {
    if !matches!(exchange, "NAS" | "NYS" | "AMS") {
        bail!("unsupported_exchange");
    }
    let snapshot = live_snapshot::load(root).context("calendar_snapshot_unavailable")?;
    let authority = evaluate_snapshot(&snapshot, exchange, at)?;
    let mut requested = trading_dates.to_vec();
    requested.sort();
    requested.dedup();
    let mut applied = Vec::new();
    let mut calendar_parts = Vec::new();
    for trading_date in requested {
        let date =
            NaiveDate::parse_from_str(&trading_date, "%Y-%m-%d").context("calendar_unknown")?;
        let entry = snapshot
            .entry("us", "regular", &date.format("%Y%m%d").to_string())
            .context("calendar_unknown")?;
        if entry.state == CalendarState::Unverified {
            bail!("calendar_unknown");
        }
        validate_live_entry(&snapshot.contract, &entry).context("calendar_evidence_invalid")?;
        let calendar_generation = intraday_generation::hash(&json!([
            "n15-b1-calendar.v1",
            "us",
            "regular",
            entry.date,
            entry.state,
            entry.state.basis(),
            entry.source,
            entry.proof,
            entry.boundary_overrides,
            entry.holiday_observation
        ]))
        .map_err(anyhow::Error::msg)?;
        calendar_parts.push(json!([trading_date, calendar_generation]));
        for window in windows(&snapshot.contract, &entry, date)? {
            applied.push(DeskSessionWindow {
                trading_date: trading_date.clone(),
                session: window.code,
                session_start_ts: window.start,
                end_ts: window.end,
                calendar_generation: calendar_generation.clone(),
                slot_generation: snapshot.contract.sha256.clone(),
            });
        }
    }
    let calendar_generation =
        intraday_generation::hash(&json!(["n15-b-calendar-range.v1", calendar_parts]))
            .map_err(anyhow::Error::msg)?;
    if !snapshot.is_current().unwrap_or(false) {
        bail!("generation_changed");
    }
    Ok(DeskAuthorityContext {
        authority,
        windows: applied,
        calendar_generation,
        slot_generation: snapshot.contract.sha256.clone(),
    })
}

/// Current authority against a caller-owned immutable snapshot.  Keeping this
/// calculation separate lets the desk chart bind authority and windows before
/// the final `is_current` check without loading a second generation.
fn evaluate_snapshot(
    snapshot: &live_snapshot::LiveSnapshot,
    exchange: &str,
    at: i64,
) -> Result<Authority> {
    let mut answer = Authority::empty(exchange, at, "unknown", "calendar_unverified");
    DateTime::from_timestamp(at, 0).context("invalid_clock")?;
    let candidate = crate::us_session::at(at).trading_date;
    let date = NaiveDate::parse_from_str(&candidate, "%Y-%m-%d")?;
    if let Some(d) = snapshot
        .contract
        .axes
        .get("us")
        .and_then(|v| v.iter().find(|w| w.code == "daytime_previous"))
    {
        if let Ok(boundary) = local_epoch(date, d.start + 86400) {
            if boundary > at {
                answer.valid_until = answer.valid_until.min(boundary);
            }
        }
    }
    let entry = snapshot.entry("us", "regular", &date.format("%Y%m%d").to_string())?;
    if entry.state == CalendarState::Unverified {
        answer.calendar_state = Some(CalendarState::Unverified);
        answer.basis = Some("unverified".into());
        answer.slot_generation = Some(snapshot.contract.sha256.clone());
        return Ok(answer);
    }
    validate_live_entry(&snapshot.contract, &entry)?;
    if unknown_import_window(&snapshot.contract,&entry,date,at)? {
        answer.reason = "import_session_unverified".into();
        return Ok(answer);
    }
    let applied = windows(&snapshot.contract, &entry, date)?;
    for window in &applied {
        for edge in [window.start, window.end] {
            if edge > at {
                answer.valid_until = answer.valid_until.min(edge);
            }
        }
    }
    let active = applied
        .iter()
        .find(|window| window.start <= at && at < window.end);
    answer.state = if entry.state.is_open() && active.is_some() {
        "open"
    } else {
        "closed"
    }
    .into();
    answer.reason = if !entry.state.is_open() {
        "calendar_closed"
    } else if active.is_none() {
        "outside_session_window"
    } else {
        "active_session"
    }
    .into();
    answer.trading_date = Some(date.format("%Y-%m-%d").to_string());
    answer.calendar_state = Some(entry.state);
    answer.basis = Some(entry.state.basis().into());
    if answer.state == "open" {
        let window = active.context("active_window")?;
        answer.active_session = Some(window.code.clone());
        answer.session_start_ts = Some(window.start);
    }
    answer.slot_generation = Some(snapshot.contract.sha256.clone());
    answer.calendar_generation = Some(
        intraday_generation::hash(&json!([
            "n15-b1-calendar.v1",
            "us",
            "regular",
            entry.date,
            entry.state,
            entry.state.basis(),
            entry.source,
            entry.proof,
            entry.boundary_overrides,
            entry.holiday_observation
        ]))
        .map_err(anyhow::Error::msg)?,
    );
    answer.authority_generation = Some(
        intraday_generation::hash(&json!([
            "n15-b1-authority.v1",
            1,
            "us",
            "regular",
            answer.state,
            answer.trading_date,
            answer.active_session,
            answer.session_start_ts,
            answer.slot_generation,
            answer.calendar_generation,
            applied
                .iter()
                .map(|window| json!([window.code, window.start, window.end]))
                .collect::<Vec<_>>()
        ]))
        .map_err(anyhow::Error::msg)?,
    );
    Ok(answer)
}
#[cfg(test)]
mod tests;
