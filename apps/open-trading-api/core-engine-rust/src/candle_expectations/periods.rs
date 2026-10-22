//! Official-period key derivation. Values are never aggregated; physical keys
//! use domestic W/M/Y bucket starts; other keys remain last-trading-date UTC midnights. A historical calendar hole must not
//! become Forming. Future uncertainty may form a period but cannot close it.
//! N7-G keeps state compatibility and reports why a period forms: collapsing
//! unknown remaining dates into normal formation hid boundary calendar waits.
use super::*;
use chrono::Datelike;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Timeframe {
    D,
    W,
    M,
    Y,
}
impl Timeframe {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "D" => Self::D,
            "W" => Self::W,
            "M" => Self::M,
            "Y" => Self::Y,
            _ => bail!("contract_error: expected_periods accepts D/W/M/Y only"),
        })
    }
    pub(crate) fn bounds(self, date: NaiveDate) -> Result<(NaiveDate, NaiveDate)> {
        let start = match self {
            Self::D => date,
            Self::W => date - Duration::days(i64::from(date.weekday().num_days_from_monday())),
            Self::M => date.with_day(1).context("month start")?,
            Self::Y => NaiveDate::from_ymd_opt(date.year(), 1, 1).context("year start")?,
        };
        let next = match self {
            Self::D => start.succ_opt(),
            Self::W => start.checked_add_signed(Duration::days(7)),
            Self::M => start.checked_add_months(chrono::Months::new(1)),
            Self::Y => start.checked_add_months(chrono::Months::new(12)),
        }
        .context("period overflow")?;
        Ok((start, next.pred_opt().context("period end")?))
    }
    pub(crate) fn label(self, date: NaiveDate) -> String {
        match self {
            Self::D => date.format("%Y-%m-%d").to_string(),
            Self::W => format!(
                "{:04}-W{:02}",
                date.iso_week().year(),
                date.iso_week().week()
            ),
            Self::M => date.format("%Y-%m").to_string(),
            Self::Y => date.format("%Y").to_string(),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct DateRange {
    /// Inclusive date range. W/M/Y expand to complete containing periods so an
    /// abbreviated query cannot hide a calendar hole earlier in that period.
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub as_of: DateTime<Utc>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PeriodState {
    Closed,
    Forming,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FormingReason {
    NotYetEnded,
    SettlementPending,
    RemainingDatesUnverified { count: usize, first: NaiveDate },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeriodKey {
    pub timeframe: Timeframe,
    pub venue: String,
    pub physical_ts: i64,
    pub label: String,
    pub first_trading_date: NaiveDate,
    pub last_trading_date: NaiveDate,
    pub state: PeriodState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forming_reason: Option<FormingReason>,
    pub settlement_at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PeriodOutcome {
    Available {
        periods: Vec<PeriodKey>,
        calendar_proof: CalendarEvidence,
    },
    KnownClosed {
        calendar_proof: CalendarEvidence,
    },
    Unavailable {
        reason: String,
        calendar_state: CalendarState,
        proof: CalendarEvidence,
    },
}
impl<C: Calendar> ExpectationEngine<C> {
    pub fn expected_periods(
        &self,
        market_session: &str,
        venue: &str,
        timeframe: &str,
        range: DateRange,
    ) -> Result<PeriodOutcome> {
        let session = MarketSession::parse(market_session)?;
        let timeframe = Timeframe::parse(timeframe)?;
        let expected_venue = match session {
            MarketSession::J => "krx",
            MarketSession::Nx => "nxt",
            MarketSession::Un => "unified",
            _ => "regular",
        };
        if venue != expected_venue {
            bail!("contract_error: market_session/venue mismatch");
        }
        if range.start > range.end || (range.end - range.start).num_days() > 36600 {
            bail!("contract_error: invalid or excessive period range");
        }
        let today = range.as_of.with_timezone(&session.zone()).date_naive();
        let mut cursor = timeframe.bounds(range.start)?.0;
        let mut periods = Vec::new();
        let mut proofs = Vec::new();
        let unavailable = |reason: String, proofs: Vec<DateProof>| PeriodOutcome::Unavailable {
            reason,
            calendar_state: CalendarState::Unverified,
            proof: self.proof(proofs),
        };
        while cursor <= range.end {
            let (start, end) = timeframe.bounds(cursor)?;
            let mut opens = Vec::new();
            let mut future_unsettled = false;
            let mut unverified_count = 0usize;
            let mut first_unverified = None;
            let mut all_closed = true;
            // Only the first NXT W/M/Y bucket crosses the existing N1 launch
            // boundary. Prelaunch dates are outside its observation domain;
            // keep the bucket label, daily checks and wholly earlier periods.
            let launch = calendar::nxt_launch_date();
            let mut date = if session == MarketSession::Nx
                && timeframe != Timeframe::D
                && start < launch
                && launch <= end
            {
                launch
            } else {
                start
            };
            while date <= end {
                match self.day(session, date, false) {
                    Ok(day) => {
                        proofs.extend(day.proofs());
                        if day.open() {
                            all_closed = false;
                            if date <= today {
                                opens.push((date, day));
                            } else {
                                future_unsettled = true;
                            }
                        }
                    }
                    Err(e) if date <= today => {
                        let reason = match e.to_string().as_str() {
                            "calendar_unverified" => "calendar_incomplete".into(),
                            _ => e.to_string(),
                        };
                        return Ok(unavailable(reason, proofs));
                    }
                    Err(_) => {
                        all_closed = false;
                        future_unsettled = true;
                        unverified_count += 1;
                        first_unverified.get_or_insert(date);
                    }
                }
                date = date.succ_opt().context("date overflow")?;
            }
            if !all_closed {
                let Some(first) = opens.first().map(|(d, _)| *d) else {
                    return Ok(unavailable("period_not_started".into(), proofs));
                };
                let (last, last_day) = opens.last_mut().expect("nonempty open dates");
                // Only the actual last trading date needs a verified selected
                // session end. Earlier date-only entries are sufficient for W/M/Y.
                last_day.settlement_entries.clear();
                for e in last_day.entries.iter().filter(|e| e.state.is_open()) {
                    let schedule = self.calendar.settlement_entry(e)?;
                    if schedule.market != e.market
                        || schedule.venue != e.venue
                        || schedule.date != e.date
                        || !schedule.state.is_open()
                    {
                        return Ok(unavailable("calendar_coordinate_mismatch".into(), proofs));
                    }
                    if !crate::official_calendar::tagged(&schedule) {
                        if let Err(error) =
                            crate::calendar_rules::validate_live_entry(&self.contract, &schedule)
                        {
                            return Ok(unavailable(error.to_string(), proofs));
                        }
                    }
                    last_day.settlement_entries.push(schedule);
                }
                let settlement_at = match self.settlement(last_day, *last, session, timeframe) {
                    Ok(at) => at,
                    Err(error) => return Ok(unavailable(error.to_string(), proofs)),
                };
                proofs.extend(last_day.proofs());
                let state = if future_unsettled || range.as_of.timestamp() < settlement_at {
                    PeriodState::Forming
                } else {
                    PeriodState::Closed
                };
                // Calendar uncertainty takes precedence over a still-open known
                // date or settlement lag. Count dates, not constituent UN venues.
                let forming_reason = if let Some(first) = first_unverified {
                    Some(FormingReason::RemainingDatesUnverified {
                        count: unverified_count,
                        first,
                    })
                } else if future_unsettled {
                    Some(FormingReason::NotYetEnded)
                } else if state == PeriodState::Forming {
                    Some(FormingReason::SettlementPending)
                } else {
                    None
                };
                periods.push(PeriodKey {
                    timeframe,
                    venue: expected_venue.into(),
                    physical_ts: (if session.market() == "kr" && timeframe != Timeframe::D {
                        start
                    } else {
                        *last
                    })
                    .and_hms_opt(0, 0, 0)
                    .context("physical midnight")?
                    .and_utc()
                    .timestamp(),
                    label: timeframe.label(start),
                    first_trading_date: first,
                    last_trading_date: *last,
                    state,
                    forming_reason,
                    settlement_at,
                });
            }
            cursor = end.succ_opt().context("period overflow")?;
        }
        let calendar_proof = self.proof(proofs);
        Ok(if periods.is_empty() {
            PeriodOutcome::KnownClosed { calendar_proof }
        } else {
            PeriodOutcome::Available {
                periods,
                calendar_proof,
            }
        })
    }

    fn settlement(
        &self,
        day: &calendar::Day,
        date: NaiveDate,
        session: MarketSession,
        timeframe: Timeframe,
    ) -> Result<i64> {
        day.settlement_entries
            .iter()
            .map(|e| {
                let axis = if e.market == "us" { "us" } else { &e.venue };
                let close = |windows: &[Window]| {
                    windows
                        .iter()
                        .filter(|w| {
                            w.emission != "None"
                                && (e.market != "us"
                                    || timeframe == Timeframe::D
                                    || w.code == "regular")
                        })
                        .map(|w| {
                            if w.emission == "SinglePrintAtBoundary" {
                                w.start
                            } else {
                                w.end
                            }
                        })
                        .max()
                        .context("no active settlement window")
                };
                let ordinary_close = close(&self.contract.axes[axis])?;
                let official = crate::official_calendar::tagged(e);
                let effective_close = if official {
                    if crate::official_calendar::import::tagged(e) {
                        crate::official_calendar::import::close(e, e.market == "us" && timeframe != Timeframe::D)?
                    } else { crate::official_calendar::close(e)? }
                } else {
                    close(&self.effective_windows(e)?)?
                };
                // Preserve N1/N0's existing daily settlement lag. Shift its close
                // with the date override; never take a closed UN component's time.
                // US official OHLCV is regular-only, but existing finality waits for
                // full-session closure (the after boundary in the one contract).
                // KRX: the official/import close already ends at the after-market
                // window (2026-09-14~), so its lag counts from the contract's
                // after-market end — every path settles at 20:10 on an ordinary
                // day and at "after-market end + 10 min" on special days.
                let lag = if e.market == "kr" {
                    let (h, m) = crate::candle_store::venue_settle_hhmm(&e.venue);
                    let base = if official
                        && crate::official_calendar::krx_after_close(e)?.is_some()
                    {
                        self.contract.axes[axis]
                            .iter()
                            .find(|w| w.code == "krx_aftermarket")
                            .map(|w| w.end)
                            .context("KRX after-market declaration")?
                    } else {
                        ordinary_close
                    };
                    (i64::from(h) * 3600 + i64::from(m) * 60 - base).max(0)
                } else {
                    0
                };
                Ok(local_epoch(date, effective_close, session.zone())? + lag)
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .max()
            .context("no open settlement component")
    }
}

/// Only domestic official W/M/Y use a bucket start in ledger date fields.
/// This is a logical key: it never rewrites a provider row's timestamp/hash.
pub(crate) fn domestic_period(market: &str, venue: &str, timeframe: &str) -> bool {
    market == "kr"
        && matches!(venue, "krx" | "nxt" | "unified")
        && matches!(timeframe, "W" | "M" | "Y")
}

pub(crate) fn logical_date(
    market: &str,
    venue: &str,
    timeframe: &str,
    date: NaiveDate,
) -> NaiveDate {
    if domestic_period(market, venue, timeframe) {
        Timeframe::parse(timeframe)
            .and_then(|tf| tf.bounds(date))
            .expect("valid period date")
            .0
    } else {
        date
    }
}
