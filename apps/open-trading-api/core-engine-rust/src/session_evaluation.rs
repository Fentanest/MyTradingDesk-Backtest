//! N2 session-evaluation contract shared by live, dry-run, preview, and backtest.
//!
//! Session clocks are loaded from the checked JSON contracts. Callers must
//! supply calendar and exact-axis boundary evidence; a weekday clock table is
//! never promoted to an open market. Entry admission fails closed while exits
//! and protection remain outside this module's gate.

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{bail, Context, Result};
use chrono::{Datelike, NaiveDate, Weekday};
use chrono_tz::{America::New_York, Asia::Seoul};
use serde::Deserialize;

#[allow(unused_imports)]
pub use crate::session_eval_core::{
    BOUNDARY_EVIDENCE_GRACE_SECONDS, BoundaryEvidence, BoundaryKind, SessionCalendarAxis,
    SessionCalendarState, SessionContracts, SessionDefinition, SessionEvaluationContext,
    normalize_session_token, session_storage_axis,
};
use crate::session_eval_core::ActivityWindow;

#[derive(Debug, Deserialize)]
struct DomesticFile {
    version: u32,
    timezone: String,
    boundaries: BTreeMap<String, i64>,
    projections: DomesticProjections,
}

#[derive(Debug, Deserialize)]
struct DomesticProjections {
    evaluation_sessions: BTreeMap<String, DomesticEvaluation>,
}

#[derive(Debug, Deserialize)]
struct DomesticEvaluation {
    market: String,
    axis: String,
    open_boundary: String,
    close_boundary: String,
}

#[derive(Debug, Deserialize)]
struct UsFile {
    version: u32,
    timezone: String,
    windows: Vec<UsWindow>,
    projections: UsProjections,
}

#[derive(Clone, Debug, Deserialize)]
struct UsWindow {
    code: String,
    start_min: i64,
    end_min: i64,
}

#[derive(Debug, Deserialize)]
struct UsProjections {
    evaluation_sessions: BTreeMap<String, UsEvaluation>,
}

#[derive(Debug, Deserialize)]
struct UsEvaluation {
    market: String,
    axis: String,
    open_min: i64,
    open_trading_date_offset_days: i32,
    close_min: i64,
    close_trading_date_offset_days: i32,
}

#[derive(Debug, Deserialize)]
struct SlotContract {
    candle_slot_windows: BTreeMap<String, Vec<SlotWindow>>,
}

#[derive(Debug, Deserialize)]
struct SlotWindow {
    #[allow(dead_code)]
    code: String,
    start_boundary: String,
    end_boundary: String,
    emission: String,
    #[serde(default)]
    boundary: Option<String>,
    #[serde(default)]
    day_offset: i32,
}

impl SessionContracts {
    pub fn load() -> Result<Self> {
        Self::from_dir(&crate::calendar_contract::contract_dir())
    }

    pub fn from_dir(dir: &Path) -> Result<Self> {
        let domestic: DomesticFile =
            serde_json::from_slice(&fs::read(dir.join("domestic-session-contract.json"))?)?;
        let us: UsFile = serde_json::from_slice(&fs::read(dir.join("us-session-contract.json"))?)?;
        let slots: SlotContract =
            serde_json::from_slice(&fs::read(dir.join("candle-slot-contract.json"))?)?;
        if domestic.version != 3 || domestic.timezone != "Asia/Seoul" {
            bail!("invalid domestic evaluation-session contract");
        }
        if us.version != 1 || us.timezone != "America/New_York" {
            bail!("invalid US evaluation-session contract");
        }
        let expected_domestic = ["J", "NX", "UN"];
        if domestic
            .projections
            .evaluation_sessions
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            != expected_domestic
        {
            bail!("missing or unknown domestic evaluation session");
        }
        let expected_us = ["after", "daytime", "premarket", "regular"];
        if us
            .projections
            .evaluation_sessions
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            != expected_us
        {
            bail!("missing or unknown US evaluation session");
        }

        let slot_ranges = |axis: &str| -> Result<Vec<ActivityWindow>> {
            let mut ranges = Vec::new();
            for window in slots
                .candle_slot_windows
                .get(axis)
                .with_context(|| format!("missing candle axis {axis}"))?
            {
                if window.emission == "None" {
                    continue;
                }
                let boundary = |name: &str| -> Result<i64> {
                    if axis == "us" {
                        let parts = name.split(':').collect::<Vec<_>>();
                        if parts.len() != 3 || parts[0] != "window" {
                            bail!("bad US window ref");
                        }
                        let index: usize = parts[1].parse()?;
                        let source = us.windows.get(index).context("US window ref")?;
                        Ok(if parts[2] == "start" {
                            source.start_min * 60
                        } else if parts[2] == "end" {
                            source.end_min * 60
                        } else {
                            bail!("bad US boundary selector")
                        } + i64::from(window.day_offset) * 86_400)
                    } else {
                        domestic
                            .boundaries
                            .get(name)
                            .copied()
                            .with_context(|| format!("unknown boundary {name}"))
                    }
                };
                let start = boundary(&window.start_boundary)?;
                let end = boundary(&window.end_boundary)?;
                if start >= end {
                    bail!("invalid activity window");
                }
                if window.emission == "SinglePrintAtBoundary" {
                    let at = boundary(
                        window
                            .boundary
                            .as_deref()
                            .context("single-print window missing boundary")?,
                    )?;
                    if at < start || at > end {
                        bail!("single-print boundary outside activity window");
                    }
                    ranges.push(ActivityWindow {
                        code: window.code.clone(),
                        start: at,
                        end: at,
                    });
                } else if window.emission == "Continuous" {
                    ranges.push(ActivityWindow {
                        code: window.code.clone(),
                        start,
                        end,
                    });
                } else {
                    bail!("unknown candle-slot emission");
                }
            }
            Ok(ranges)
        };

        let mut sessions = BTreeMap::new();
        for (code, row) in domestic.projections.evaluation_sessions {
            let expected_axis = match code.as_str() {
                "J" => "krx",
                "NX" => "nxt",
                "UN" => "unified",
                _ => unreachable!(),
            };
            if row.market != "kr" || row.axis != expected_axis {
                bail!("invalid domestic evaluation axis");
            }
            let open = domestic
                .boundaries
                .get(&row.open_boundary)
                .copied()
                .context("unknown evaluation open boundary")?;
            let close = domestic
                .boundaries
                .get(&row.close_boundary)
                .copied()
                .context("unknown evaluation close boundary")?;
            if !(0..86_400).contains(&open) || !(1..=86_400).contains(&close) || open >= close {
                bail!("invalid domestic evaluation boundaries");
            }
            let activity_windows_by_venue = match code.as_str() {
                "J" => BTreeMap::from([("krx".to_string(), slot_ranges("krx")?)]),
                "NX" => BTreeMap::from([("nxt".to_string(), slot_ranges("nxt")?)]),
                "UN" => BTreeMap::from([
                    ("krx".to_string(), slot_ranges("krx")?),
                    ("nxt".to_string(), slot_ranges("nxt")?),
                ]),
                _ => unreachable!(),
            };
            let activity_windows = activity_windows_by_venue
                .values()
                .flatten()
                .map(|window| (window.start, window.end))
                .collect();
            sessions.insert(
                code.clone(),
                SessionDefinition {
                    market: row.market,
                    code,
                    axis: row.axis,
                    timezone: Seoul,
                    open_minute: (open / 60) as u32,
                    open_day_offset: 0,
                    close_minute: (close / 60) as u32,
                    close_day_offset: 0,
                    activity_windows,
                    activity_windows_by_venue,
                },
            );
        }
        for (code, row) in us.projections.evaluation_sessions {
            if row.market != "us"
                || row.axis != code
                || !(0..1_440).contains(&row.open_min)
                || !(1..=1_440).contains(&row.close_min)
            {
                bail!("invalid US evaluation session");
            }
            let start = i64::from(row.open_trading_date_offset_days) * 86_400 + row.open_min * 60;
            let end = i64::from(row.close_trading_date_offset_days) * 86_400 + row.close_min * 60;
            let expected_open_day_offset = if code == "daytime" { -1 } else { 0 };
            if start >= end
                || row.open_trading_date_offset_days != expected_open_day_offset
                || row.close_trading_date_offset_days != 0
            {
                bail!("invalid US trading-date wrap");
            }
            // The selected US session must be the exact union of matching
            // declared windows, shifted to the trading-date coordinate.
            let mut declared_windows = us
                .windows
                .iter()
                .filter(|window| window.code == code)
                .map(|window| {
                    let offset = if code == "daytime" && window.start_min >= 20 * 60 {
                        -86_400
                    } else {
                        0
                    };
                    ActivityWindow {
                        code: window.code.clone(),
                        start: window.start_min * 60 + offset,
                        end: window.end_min * 60 + offset,
                    }
                })
                .collect::<Vec<_>>();
            declared_windows.sort_by_key(|window| (window.start, window.end));
            if declared_windows.first().map(|value| value.start) != Some(start)
                || declared_windows.last().map(|value| value.end) != Some(end)
            {
                bail!("US evaluation projection/window mismatch");
            }
            let activity_windows = declared_windows
                .iter()
                .map(|window| (window.start, window.end))
                .collect();
            sessions.insert(
                code.clone(),
                SessionDefinition {
                    market: row.market,
                    code,
                    axis: row.axis,
                    timezone: New_York,
                    open_minute: row.open_min as u32,
                    open_day_offset: row.open_trading_date_offset_days,
                    close_minute: row.close_min as u32,
                    close_day_offset: row.close_trading_date_offset_days,
                    activity_windows,
                    activity_windows_by_venue: BTreeMap::from([(
                        "regular".to_string(),
                        declared_windows,
                    )]),
                },
            );
        }
        Ok(Self { sessions })
    }
}

impl SessionEvaluationContext {
    pub fn live(
        data_root: &str,
        market_session: &str,
        evaluation_at: i64,
        process_started_at: i64,
        evidence: Option<BoundaryEvidence>,
    ) -> Result<Self, String> {
        let contracts = SessionContracts::load().map_err(|error| error.to_string())?;
        Self::live_with(&contracts, market_session, evaluation_at, process_started_at, evidence, |def, date| {
            live_calendar_state(data_root, def, date)
        })
    }
}

fn live_calendar_state(
    data_root: &str,
    definition: &SessionDefinition,
    trading_date: NaiveDate,
) -> SessionCalendarState {
    if matches!(trading_date.weekday(), Weekday::Sat | Weekday::Sun) {
        return SessionCalendarState::KnownClosed;
    }
    let snapshot = match crate::data_integrity_ledger::live_snapshot::load(data_root) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            return SessionCalendarState::Unknown {
                reason: error.to_string(),
            }
        }
    };
    let venues: &[&str] = match definition.axis.as_str() {
        "krx" => &["krx"],
        "nxt" => &["nxt"],
        "unified" if trading_date < NaiveDate::from_ymd_opt(2025, 3, 4).unwrap() => &["krx"],
        "unified" => &["krx", "nxt"],
        _ => &["regular"],
    };
    let date = trading_date.format("%Y%m%d").to_string();
    let mut entries = Vec::new();
    for venue in venues {
        match snapshot.entry(&definition.market, venue, &date) {
            Ok(entry) if entry.state.is_confirmed() => {
                if let Err(error) =
                    crate::data_integrity_ledger::validate_boundary(&snapshot.contract, &entry)
                {
                    return SessionCalendarState::Unknown {
                        reason: error.to_string(),
                    };
                }
                entries.push(entry);
            }
            Ok(_) => {
                return SessionCalendarState::Unknown {
                    reason: "calendar_unverified".to_string(),
                }
            }
            Err(error) => {
                return SessionCalendarState::Unknown {
                    reason: if definition.axis == "unified" {
                        "unified_calendar_incomplete".to_string()
                    } else {
                        error.to_string()
                    },
                }
            }
        }
    }
    if entries.iter().all(|entry| !entry.state.is_open()) {
        return SessionCalendarState::KnownClosed;
    }
    SessionCalendarState::KnownOpen {
        axes: entries
            .into_iter()
            .filter(|entry| entry.state.is_open())
            .map(|entry| SessionCalendarAxis {
                venue: entry.venue,
                boundary_overrides: entry.boundary_overrides,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contracts() -> SessionContracts {
        SessionContracts::load().unwrap()
    }

    use crate::test_support::time::epoch as ts;

    #[test]
    fn contract_defines_all_seven_axes_without_default_fallback() {
        let value = contracts();
        let expected = [
            ("J", "krx", 9 * 60, 15 * 60 + 30),
            ("NX", "nxt", 8 * 60, 20 * 60),
            ("UN", "unified", 8 * 60, 20 * 60),
            ("daytime", "daytime", 20 * 60, 4 * 60),
            ("premarket", "premarket", 4 * 60, 9 * 60 + 30),
            ("regular", "regular", 9 * 60 + 30, 16 * 60),
            ("after", "after", 16 * 60, 20 * 60),
        ];
        for (code, axis, open, close) in expected {
            let row = value.session(code).unwrap();
            assert_eq!(
                (&*row.axis, row.open_minute, row.close_minute),
                (axis, open, close)
            );
        }
        assert!(value.session("").is_err());
        assert!(value.session("krx").is_err());
    }

    #[test]
    fn daytime_wrap_and_dst_both_directions_use_et_trading_date() {
        let row = contracts().session("daytime").unwrap().clone();
        for instant in ["2026-03-08T20:00:00-04:00", "2026-11-01T20:00:00-05:00"] {
            let at = ts(instant);
            let date = row.trading_date(at).unwrap();
            assert_eq!(date.weekday(), Weekday::Mon);
            assert_eq!(row.boundary_epoch(date, BoundaryKind::Open).unwrap(), at);
        }
    }

    #[test]
    fn overrides_reject_outer_bounds_and_internal_axis_gaps() {
        let value = contracts();
        assert!(value
            .session("J")
            .unwrap()
            .validate_override("08:30")
            .is_err());
        assert!(value
            .session("NX")
            .unwrap()
            .validate_override("08:55")
            .is_err());
        assert!(value
            .session("NX")
            .unwrap()
            .validate_override("09:01")
            .is_ok());
        assert!(value
            .session("UN")
            .unwrap()
            .validate_override("08:55")
            .is_err());
        assert!(value
            .session("regular")
            .unwrap()
            .validate_override("12:00")
            .is_ok());
    }

    #[test]
    fn boundary_requires_exact_axis_completion_grace_and_no_retroactive_fire() {
        let row = contracts().session("J").unwrap().clone();
        let date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let open = row.boundary_epoch(date, BoundaryKind::Open).unwrap();
        let context = |available_at, process_started_at, axis: &str| {
            SessionEvaluationContext::injected(
                row.clone(),
                date,
                SessionCalendarState::KnownOpen { axes: vec![] },
                open + 60,
                process_started_at,
                Some(BoundaryEvidence {
                    axis: axis.into(),
                    completed_at: open + 60,
                    available_at,
                    source: "fixture_1m".into(),
                }),
            )
        };
        assert!(context(open + 60, open - 1, "krx")
            .boundary_due(BoundaryKind::Open, None)
            .unwrap());
        assert!(!context(open + 181, open - 1, "krx")
            .boundary_due(BoundaryKind::Open, None)
            .unwrap());
        assert!(!context(open + 60, open + 1, "krx")
            .boundary_due(BoundaryKind::Open, None)
            .unwrap());
        assert_eq!(
            context(open + 60, open - 1, "nxt").boundary_due(BoundaryKind::Open, None),
            Err("calendar_open_no_exact_axis_evidence".to_string())
        );
    }

    #[test]
    fn unknown_blocks_entry_but_does_not_claim_exit_policy() {
        let row = contracts().session("J").unwrap().clone();
        let date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
        let context = SessionEvaluationContext::injected(
            row,
            date,
            SessionCalendarState::Unknown {
                reason: "calendar_unverified".into(),
            },
            ts("2026-09-07T10:00:00+09:00"),
            ts("2026-09-07T08:00:00+09:00"),
            None,
        );
        assert_eq!(
            context.entry_allowed(),
            Err("calendar_unknown_no_boundary_evidence".to_string())
        );
    }

    #[test]
    fn daily_us_storage_is_official_regular_while_intraday_is_selected() {
        assert_eq!(session_storage_axis("daytime", true).unwrap(), "us");
        assert_eq!(session_storage_axis("daytime", false).unwrap(), "daytime");
        assert_eq!(session_storage_axis("UN", true).unwrap(), "unified");
    }
}
