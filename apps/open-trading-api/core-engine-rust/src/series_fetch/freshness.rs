//! N7-F freshness consumes N2 expectations, never a second market calendar.
//! Historical minute reads end before the current session's live leg; the
//! merged series must independently reach the latest settled slot. Requiring
//! today's feed in yesterday's physical CSV would disable healthy entries.
//! The market trading-date projection is shared with auxiliary minute
//! validation so US daytime wrap cannot silently use the ET wall date.
use crate::candle_expectations::{ExpectationEngine, LedgerCalendar};
#[cfg(test)]
use crate::candle_expectations::{Calendar, DateRange, PeriodOutcome, PeriodState, SlotOutcome};
#[cfg(test)]
use chrono::{DateTime, Duration, NaiveDate, Utc};

#[cfg(test)]
pub(crate) fn session_venue(session: &str) -> Result<&'static str, String> {
    match session {
        "J" => Ok("krx"),
        "NX" => Ok("nxt"),
        "UN" => Ok("unified"),
        "regular" | "premarket" | "after" | "daytime" => Ok("us"),
        _ => Err("candle_freshness: market_session unavailable".into()),
    }
}

pub(crate) fn load(data_root: &str) -> Result<ExpectationEngine<LedgerCalendar>, String> {
    ExpectationEngine::load(std::path::Path::new(data_root), 0).map_err(|e| e.to_string())
}

/// Bind a loaded N2 expectation snapshot to the exact calendar/contract file
/// generations that produced it. A concurrent authority replacement is a hard
/// error instead of permission to reuse history under a mismatched proof.
#[cfg(test)]
pub(crate) fn load_proven(
    data_root: &str,
) -> Result<
    (
        ExpectationEngine<LedgerCalendar>,
        crate::historical_reader::HistoricalReadSnapshot,
    ),
    String,
> {
    let before = crate::historical_reader::HistoricalAuthorityProof::capture(data_root)?;
    let engine = load(data_root)?;
    let after = crate::historical_reader::HistoricalAuthorityProof::capture(data_root)?;
    if before != after {
        return Err("candle_freshness: calendar/contract changed during load".into());
    }
    Ok((
        engine,
        crate::historical_reader::HistoricalReadSnapshot::new(after),
    ))
}

#[cfg(test)]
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

/// Physical labels, not wall-clock expiry: closed days can retain Friday bars,
/// while unknown dates must fail closed. The bounded lookback is a search limit,
/// never evidence that a missing or unverified session was closed.
#[cfg(test)]
pub(crate) fn required_end<C: Calendar>(
    engine: &ExpectationEngine<C>,
    session: &str,
    timeframe: &str,
    now: DateTime<Utc>,
    historical: bool,
) -> Result<i64, String> {
    let venue = session_venue(session)?;
    let intraday = crate::candle_store::minute_ncnt(timeframe).is_some();
    let today = trading_date(session, now, intraday)?;
    let normalized = crate::historical_reader::normalize_timeframe(timeframe);
    // Skip the current trading date only for the separate minute store leg.
    let mut date = today - Duration::days(i64::from(historical && intraday));
    for _ in 0..370 {
        if intraday {
            match engine
                .expected_slots(session, date, &normalized)
                .map_err(|e| e.to_string())?
            {
                SlotOutcome::Available { slots, .. } => {
                    if let Some(ts) = slots
                        .iter()
                        .filter(|s| s.settled_at <= now.timestamp())
                        .map(|s| s.ts)
                        .max()
                    {
                        return Ok(ts);
                    }
                }
                SlotOutcome::KnownClosed { .. } => {}
                SlotOutcome::Unavailable { reason, .. } => return Err(reason),
            }
        } else {
            match engine
                .expected_periods(
                    session,
                    if venue == "us" { "regular" } else { venue },
                    &normalized,
                    DateRange {
                        start: date,
                        end: date,
                        as_of: now,
                    },
                )
                .map_err(|e| e.to_string())?
            {
                PeriodOutcome::Available { periods, .. } => {
                    if let Some(ts) = periods
                        .iter()
                        .filter(|p| p.state == PeriodState::Closed)
                        .map(|p| p.physical_ts)
                        .max()
                    {
                        return Ok(ts);
                    }
                    // Skip the entire forming period using N2's key bounds;
                    // requesting each date of a year would reread it 365 times.
                    date = crate::candle_expectations::Timeframe::parse(&normalized)
                        .and_then(|tf| tf.bounds(date))
                        .map_err(|e| e.to_string())?
                        .0;
                }
                PeriodOutcome::KnownClosed { .. } => {}
                PeriodOutcome::Unavailable { reason, .. } => return Err(reason),
            }
        }
        date = date.pred_opt().ok_or("candle_freshness: date underflow")?;
    }
    Err("candle_freshness: no settled expectation within search window".into())
}

#[cfg(test)]
pub(crate) fn check(
    candles: &[crate::candle::Candle],
    required: &Result<i64, String>,
    session: &str,
    timeframe: &str,
) -> Result<(), String> {
    let required = *required.as_ref().map_err(Clone::clone)?;
    let timeframe = crate::historical_reader::normalize_timeframe(timeframe);
    let venue = session_venue(session).unwrap_or("us");
    let domestic = venue != "us" && matches!(timeframe.as_str(), "W" | "M" | "Y");
    let key = |ts| {
        DateTime::from_timestamp(ts, 0).map(|dt| {
            crate::candle_expectations::logical_date("kr", venue, &timeframe, dt.date_naive())
        })
    };
    if candles.iter().any(|c| {
        (if domestic {
            key(c.ts).is_some() && key(c.ts) == key(required)
        } else {
            c.ts == required
        }) && c.close.is_finite()
            && c.close > 0.0
    }) {
        Ok(())
    } else {
        Err(format!(
            "candle_stale: required_end_ts={required}, newest_ts={:?}",
            candles.last().map(|c| c.ts)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_expectations::{
        tests::{entry, ordinary, MemoryCalendar},
        CalendarState,
    };

    #[test]
    fn u28a_freshness_matches_closed_bucket_and_keeps_us_exact_label() {
        let mut calendar =
            crate::candle_expectations::tests::period_calendar("20260907", "20260913");
        let monday = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
        calendar
            .0
            .get_mut(&("kr".into(), "krx".into(), monday))
            .unwrap()
            .state = CalendarState::ConfirmedClosed;
        let engine = crate::candle_expectations::tests::engine(calendar.clone());
        let now = DateTime::parse_from_rfc3339("2026-09-13T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let required = required_end(&engine, "J", "W", now, false);
        let row = |date: NaiveDate| {
            crate::candle::Candle::new(
                date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                1.,
                1.,
                1.,
                1.,
                1.,
            )
        };
        assert_eq!(required.as_ref().unwrap(), &row(monday).ts);
        assert!(check(&[row(monday)], &required, "J", "W").is_ok());
        assert!(check(&[row(monday.succ_opt().unwrap())], &required, "J", "W").is_ok());
        assert!(check(&[row(monday - Duration::days(7))], &required, "J", "W").is_err());
        let us = required_end(&engine, "regular", "W", now, false);
        assert!(check(&[row(monday)], &us, "regular", "W").is_err());
        assert!(check(&[row(monday + Duration::days(4))], &us, "regular", "W").is_ok());
        calendar
            .0
            .remove(&("kr".into(), "krx".into(), monday + Duration::days(2)));
        assert!(required_end(
            &crate::candle_expectations::tests::engine(calendar),
            "J",
            "W",
            now,
            false
        )
        .is_err());
    }

    #[test]
    fn n7f_holiday_weekend_and_minute_expectations_use_n2() {
        let mut calendar = MemoryCalendar::default();
        for day in 31..=37 {
            let date = NaiveDate::from_ymd_opt(2026, 8, 31).unwrap() + Duration::days(day - 31);
            for (market, venue) in [("kr", "krx"), ("kr", "nxt"), ("us", "regular")] {
                let e = if day <= 34 {
                    ordinary(market, venue, date)
                } else {
                    entry(market, venue, date, CalendarState::ConfirmedClosed)
                };
                calendar.0.insert((market.into(), venue.into(), date), e);
            }
        }
        let engine = ExpectationEngine::with_calendar(
            calendar.clone(),
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap();
        let now = DateTime::parse_from_rfc3339("2026-09-06T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let thursday = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let required = thursday.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for session in ["J", "NX", "UN", "regular", "daytime"] {
            for timeframe in ["D", "W"] {
                assert_eq!(
                    required_end(&engine, session, timeframe, now, false).unwrap(),
                    if matches!(session, "J" | "NX" | "UN") && timeframe == "W" {
                        NaiveDate::from_ymd_opt(2026, 8, 31)
                            .unwrap()
                            .and_hms_opt(0, 0, 0)
                            .unwrap()
                            .and_utc()
                            .timestamp()
                    } else {
                        required
                    },
                    "{session}/{timeframe}"
                );
            }
            let SlotOutcome::Available { slots, .. } =
                engine.expected_slots(session, thursday, "1m").unwrap()
            else {
                panic!("slots")
            };
            assert_eq!(
                required_end(&engine, session, "1m", now, false).unwrap(),
                slots.last().unwrap().ts
            );
        }
        calendar
            .0
            .remove(&("kr".into(), "nxt".into(), now.date_naive()));
        let unknown = ExpectationEngine::with_calendar(
            calendar,
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap();
        assert!(required_end(&unknown, "UN", "1m", now, false).is_err());
    }

    #[test]
    fn n7f_live_minute_and_physical_history_have_separate_ends() {
        let mut calendar = MemoryCalendar::default();
        for day in [2, 3] {
            let date = NaiveDate::from_ymd_opt(2026, 9, day).unwrap();
            calendar.0.insert(
                ("kr".into(), "krx".into(), date),
                ordinary("kr", "krx", date),
            );
        }
        let engine = ExpectationEngine::with_calendar(
            calendar,
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap();
        let now = DateTime::parse_from_rfc3339("2026-09-03T10:05:00+09:00")
            .unwrap()
            .with_timezone(&Utc);
        let latest = required_end(&engine, "J", "1m", now, false).unwrap();
        let history = required_end(&engine, "J", "1m", now, true).unwrap();
        assert_eq!(latest, now.timestamp() - 60);
        assert!(history < latest - 3600);
        assert!(check(
            &[crate::candle::Candle::new(
                history, 100.0, 100.0, 100.0, 100.0, 0.0
            )],
            &Ok(latest),
            "J",
            "1m"
        )
        .is_err());
    }
}
