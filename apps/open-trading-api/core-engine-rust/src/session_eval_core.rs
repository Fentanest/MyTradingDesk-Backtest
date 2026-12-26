//! Shared pure N2 session-evaluation types and boundary/override/admission logic
//! (0-diff WTS + BT). Disk contract loading and live calendar snapshots stay local.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::calendar_contract::BoundaryOverrides;

pub const BOUNDARY_EVIDENCE_GRACE_SECONDS: i64 = 180;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDefinition {
    pub market: String,
    pub code: String,
    pub axis: String,
    pub timezone: Tz,
    pub open_minute: u32,
    pub open_day_offset: i32,
    pub close_minute: u32,
    pub close_day_offset: i32,
    pub activity_windows: Vec<(i64, i64)>,
    pub(crate) activity_windows_by_venue: BTreeMap<String, Vec<ActivityWindow>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActivityWindow {
    pub(crate) code: String,
    pub(crate) start: i64,
    pub(crate) end: i64,
}

impl SessionDefinition {
    pub fn is_us(&self) -> bool {
        self.market == "us"
    }

    pub fn local_minutes(&self, ts: i64) -> Result<u32> {
        let utc = DateTime::<Utc>::from_timestamp(ts, 0).context("invalid evaluation timestamp")?;
        let local = utc.with_timezone(&self.timezone);
        Ok(local.hour() * 60 + local.minute())
    }

    pub fn trading_date(&self, ts: i64) -> Result<NaiveDate> {
        let utc = DateTime::<Utc>::from_timestamp(ts, 0).context("invalid evaluation timestamp")?;
        let local = utc.with_timezone(&self.timezone);
        let mut date = local.date_naive();
        if self.is_us() && local.hour() * 60 + local.minute() >= 20 * 60 {
            date = date.succ_opt().context("trading date overflow")?;
        }
        Ok(date)
    }

    #[allow(dead_code)]
    pub fn boundary_epoch(&self, date: NaiveDate, kind: BoundaryKind) -> Result<i64> {
        let (minute, offset) = match kind {
            BoundaryKind::Open => (self.open_minute, self.open_day_offset),
            BoundaryKind::Close => (self.close_minute, self.close_day_offset),
        };
        let local_date = date
            .checked_add_signed(Duration::days(i64::from(offset)))
            .context("boundary date overflow")?;
        let local = local_date
            .and_hms_opt(minute / 60, minute % 60, 0)
            .context("invalid session boundary")?;
        self.timezone
            .from_local_datetime(&local)
            .single()
            .map(|value| value.timestamp())
            .context("ambiguous/nonexistent session boundary")
    }

    pub fn validate_override(&self, value: &str) -> Result<u32, String> {
        let minute = parse_hhmm(value)?;
        let relative = i64::from(minute) * 60;
        let outer_open =
            i64::from(self.open_day_offset) * 86_400 + i64::from(self.open_minute) * 60;
        let outer_close =
            i64::from(self.close_day_offset) * 86_400 + i64::from(self.close_minute) * 60;
        let relative = if outer_open < 0 && relative >= i64::from(self.open_minute) * 60 {
            relative - 86_400
        } else {
            relative
        };
        if relative < outer_open || relative > outer_close {
            return Err(format!(
                "session override {value} is outside {} {} boundary",
                self.code, self.timezone
            ));
        }
        if !self
            .activity_windows
            .iter()
            .any(|(start, end)| relative >= *start && relative <= *end)
        {
            return Err(format!(
                "session override {value} falls in an internal non-trading gap for {}",
                self.code
            ));
        }
        Ok(minute)
    }
}

#[derive(Clone, Debug)]
pub struct SessionContracts {
    pub(crate) sessions: BTreeMap<String, SessionDefinition>,
}

impl SessionContracts {
    pub fn session(&self, raw: &str) -> Result<&SessionDefinition, String> {
        let key =
            normalize_session_token(raw).ok_or_else(|| format!("unknown market_session: {raw}"))?;
        self.sessions
            .get(key)
            .ok_or_else(|| format!("missing evaluation session: {key}"))
    }
}

pub fn normalize_session_token(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "J" => Some("J"),
        "NX" => Some("NX"),
        "UN" => Some("UN"),
        value if value.eq_ignore_ascii_case("daytime") => Some("daytime"),
        value if value.eq_ignore_ascii_case("premarket") => Some("premarket"),
        value if value.eq_ignore_ascii_case("regular") => Some("regular"),
        value if value.eq_ignore_ascii_case("after") => Some("after"),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn session_storage_axis(session: &str, daily_or_longer: bool) -> Result<&'static str, String> {
    let session = normalize_session_token(session)
        .ok_or_else(|| format!("unknown market_session: {session}"))?;
    Ok(match session {
        "J" => "krx",
        "NX" => "nxt",
        "UN" => "unified",
        "daytime" | "premarket" | "regular" | "after" if daily_or_longer => "us",
        "daytime" => "daytime",
        "premarket" => "premarket",
        "regular" => "regular",
        "after" => "after",
        _ => unreachable!(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryKind {
    Open,
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundaryEvidence {
    pub axis: String,
    pub completed_at: i64,
    pub available_at: i64,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionCalendarState {
    KnownOpen { axes: Vec<SessionCalendarAxis> },
    KnownClosed,
    Unknown { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCalendarAxis {
    pub venue: String,
    pub boundary_overrides: Option<BoundaryOverrides>,
}

#[derive(Clone, Debug)]
pub struct SessionEvaluationContext {
    pub definition: SessionDefinition,
    pub trading_date: NaiveDate,
    pub calendar_state: SessionCalendarState,
    pub evidence: Option<BoundaryEvidence>,
    pub evaluation_at: i64,
    pub process_started_at: i64,
    pub grace_seconds: i64,
    pub job_id: String,
    pub symbol: String,
}

impl SessionEvaluationContext {
    /// Pure builder backing `SessionEvaluationContext::live`.
    #[allow(dead_code)]
    pub(crate) fn live_with<F>(
        contracts: &SessionContracts,
        market_session: &str,
        evaluation_at: i64,
        process_started_at: i64,
        evidence: Option<BoundaryEvidence>,
        resolve_calendar: F,
    ) -> Result<Self, String>
    where
        F: FnOnce(&SessionDefinition, NaiveDate) -> SessionCalendarState,
    {
        let definition = contracts.session(market_session)?.clone();
        let trading_date = definition
            .trading_date(evaluation_at)
            .map_err(|error| error.to_string())?;
        let calendar_state = resolve_calendar(&definition, trading_date);
        Ok(Self {
            definition,
            trading_date,
            calendar_state,
            evidence,
            evaluation_at,
            process_started_at,
            grace_seconds: BOUNDARY_EVIDENCE_GRACE_SECONDS,
            job_id: String::new(),
            symbol: String::new(),
        })
    }

    #[allow(dead_code)]
    pub fn injected(
        definition: SessionDefinition,
        trading_date: NaiveDate,
        calendar_state: SessionCalendarState,
        evaluation_at: i64,
        process_started_at: i64,
        evidence: Option<BoundaryEvidence>,
    ) -> Self {
        Self {
            definition,
            trading_date,
            calendar_state,
            evidence,
            evaluation_at,
            process_started_at,
            grace_seconds: BOUNDARY_EVIDENCE_GRACE_SECONDS,
            job_id: String::new(),
            symbol: String::new(),
        }
    }

    pub fn with_grace_seconds(mut self, grace_seconds: i64) -> Self {
        self.grace_seconds = grace_seconds.max(BOUNDARY_EVIDENCE_GRACE_SECONDS);
        self
    }

    pub fn scoped(mut self, job_id: impl Into<String>, symbol: impl Into<String>) -> Self {
        self.job_id = job_id.into();
        self.symbol = symbol.into();
        self
    }

    pub fn apply_expression_state(&self, state: &mut BTreeMap<String, serde_json::Value>) {
        state.insert(
            "__n2_session_timezone".to_string(),
            serde_json::Value::String(self.definition.timezone.name().to_string()),
        );
        state.insert(
            "__n2_trading_date".to_string(),
            serde_json::Value::String(self.trading_date.to_string()),
        );
        state.insert(
            "__n2_market_session".to_string(),
            serde_json::Value::String(self.definition.code.clone()),
        );
    }

    pub fn local_minutes(&self) -> Result<u32, String> {
        self.definition
            .local_minutes(self.evaluation_at)
            .map_err(|error| error.to_string())
    }

    pub fn exact_axis_evidence(&self) -> bool {
        self.evidence.as_ref().is_some_and(|evidence| {
            evidence.axis == self.definition.axis
                || (self.definition.axis == "unified" && evidence.axis == "unified")
        })
    }

    pub(crate) fn effective_activity_windows(&self) -> Result<Vec<(i64, i64)>, String> {
        let SessionCalendarState::KnownOpen { axes } = &self.calendar_state else {
            return Ok(self.definition.activity_windows.clone());
        };
        if axes.is_empty() {
            return Ok(self.definition.activity_windows.clone());
        }
        let mut result = Vec::new();
        for axis in axes {
            let defaults = self
                .definition
                .activity_windows_by_venue
                .get(&axis.venue)
                .ok_or_else(|| format!("calendar axis {} does not match session", axis.venue))?;
            let Some(overrides) = &axis.boundary_overrides else {
                result.extend(defaults.iter().map(|window| (window.start, window.end)));
                continue;
            };
            if overrides.timezone != self.definition.timezone.name() {
                return Err("calendar override timezone mismatch".to_string());
            }
            for window in &overrides.windows {
                let Some(declared) = defaults
                    .iter()
                    .find(|declared| declared.code == window.window_code)
                else {
                    if self.definition.is_us() {
                        continue;
                    }
                    return Err(format!(
                        "calendar override window {} does not match session",
                        window.window_code
                    ));
                };
                let offset = declared.start.div_euclid(86_400) * 86_400;
                let start = parse_hhmmss(&window.start)? + offset;
                let end = parse_hhmmss(&window.end)? + offset;
                if declared.start == declared.end {
                    let point = if end - start == 1 { start } else { end };
                    result.push((point, point));
                } else {
                    if start >= end {
                        return Err("calendar override activity window is empty".to_string());
                    }
                    result.push((start, end));
                }
            }
        }
        if result.is_empty() {
            return Err("calendar open state has no active selected-session window".to_string());
        }
        result.sort_unstable();
        Ok(result)
    }

    pub(crate) fn relative_minute(&self, minute: u32) -> i64 {
        let seconds = i64::from(minute) * 60;
        if self.definition.open_day_offset < 0 && minute >= self.definition.open_minute {
            seconds - 86_400
        } else {
            seconds
        }
    }

    pub(crate) fn effective_boundary_epoch(
        &self,
        kind: BoundaryKind,
        override_hhmm: Option<&str>,
    ) -> Result<i64, String> {
        let windows = self.effective_activity_windows()?;
        let relative = if let Some(value) = override_hhmm {
            let minute = self.definition.validate_override(value)?;
            let relative = self.relative_minute(minute);
            if !windows
                .iter()
                .any(|(start, end)| relative >= *start && relative <= *end)
            {
                return Err(format!(
                    "session override {value} is inactive for this trading date"
                ));
            }
            relative
        } else {
            match kind {
                BoundaryKind::Open => windows.iter().map(|window| window.0).min(),
                BoundaryKind::Close => windows.iter().map(|window| window.1).max(),
            }
            .ok_or_else(|| "selected session has no effective boundary".to_string())?
        };
        let wall = self
            .trading_date
            .and_hms_opt(0, 0, 0)
            .ok_or_else(|| "invalid trading date".to_string())?
            .checked_add_signed(Duration::seconds(relative))
            .ok_or_else(|| "effective boundary overflow".to_string())?;
        self.definition
            .timezone
            .from_local_datetime(&wall)
            .single()
            .map(|value| value.timestamp())
            .ok_or_else(|| "ambiguous/nonexistent effective boundary".to_string())
    }

    pub fn entry_allowed(&self) -> Result<(), String> {
        match &self.calendar_state {
            SessionCalendarState::KnownClosed => Err("calendar_known_closed".to_string()),
            SessionCalendarState::KnownOpen { .. } => Ok(()),
            SessionCalendarState::Unknown { .. } if self.exact_axis_evidence() => Ok(()),
            SessionCalendarState::Unknown { .. } => {
                Err("calendar_unknown_no_boundary_evidence".to_string())
            }
        }
    }

    pub fn boundary_due(
        &self,
        kind: BoundaryKind,
        override_hhmm: Option<&str>,
    ) -> Result<bool, String> {
        self.entry_allowed()?;
        if !self.exact_axis_evidence() {
            return Err("calendar_open_no_exact_axis_evidence".to_string());
        }
        let boundary = self.effective_boundary_epoch(kind, override_hhmm)?;
        if boundary < self.process_started_at || self.evaluation_at < boundary {
            return Ok(false);
        }
        let Some(evidence) = &self.evidence else {
            return Ok(false);
        };
        Ok(evidence.completed_at >= boundary
            && evidence.available_at >= evidence.completed_at
            && evidence.available_at <= boundary.saturating_add(self.grace_seconds)
            && evidence.available_at <= self.evaluation_at)
    }

    pub fn event_key(
        &self,
        job: &str,
        symbol: &str,
        trigger_node: &str,
        kind: BoundaryKind,
        override_hhmm: Option<&str>,
    ) -> Result<String, String> {
        let boundary = self.effective_boundary_epoch(kind, override_hhmm)?;
        Ok(format!(
            "{}|{}|{}|{}|{}|{}",
            job, symbol, trigger_node, self.definition.code, self.trading_date, boundary
        ))
    }
}

pub(crate) fn parse_hhmm(value: &str) -> Result<u32, String> {
    let (hour, minute) = value
        .trim()
        .split_once(':')
        .ok_or_else(|| format!("invalid HH:MM: {value}"))?;
    let hour: u32 = hour
        .parse()
        .map_err(|_| format!("invalid HH:MM: {value}"))?;
    let minute: u32 = minute
        .parse()
        .map_err(|_| format!("invalid HH:MM: {value}"))?;
    if hour > 23 || minute > 59 {
        return Err(format!("invalid HH:MM: {value}"));
    }
    Ok(hour * 60 + minute)
}

pub(crate) fn parse_hhmmss(value: &str) -> Result<i64, String> {
    let mut parts = value.trim().split(':');
    let hour: i64 = parts
        .next()
        .ok_or_else(|| format!("invalid HH:MM:SS: {value}"))?
        .parse()
        .map_err(|_| format!("invalid HH:MM:SS: {value}"))?;
    let minute: i64 = parts
        .next()
        .ok_or_else(|| format!("invalid HH:MM:SS: {value}"))?
        .parse()
        .map_err(|_| format!("invalid HH:MM:SS: {value}"))?;
    let second: i64 = parts
        .next()
        .ok_or_else(|| format!("invalid HH:MM:SS: {value}"))?
        .parse()
        .map_err(|_| format!("invalid HH:MM:SS: {value}"))?;
    let extra = parts.next().is_some();
    if !extra && (hour, minute, second) == (24, 0, 0) {
        return Ok(86_400);
    }
    if extra
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return Err(format!("invalid HH:MM:SS: {value}"));
    }
    Ok(hour * 3_600 + minute * 60 + second)
}
