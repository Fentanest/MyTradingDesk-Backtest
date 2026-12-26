//! U11 shares grid assembly between official and basis-preserving live entry.
//! Casting projected dates to confirmed was rejected; only admission differs.
//! N2 §11: public, read-only expected slots and official-period keys for N10/N9.
//! The N1 contract loader owns emission/merge/overlap validation; clock tables
//! are consumed, never copied. Contract-only projection does not confer calendar proof.
//!
//! Retained LS fixtures prove interval-end labels, the 120-second closing 3m
//! bar, and 15m/30m closing-auction merges. Blind nominal subtraction was
//! rejected: 15:20 - 3m is 15:17, while the actual bucket begins at 15:18.
//! Boundary-fixed normalization below is a contract helper, not a store writer
//! or migration. Native 60m and OHLCV synthesis are deliberately outside this
//! API. Actual-bar presence and missing-bar decisions remain N9-owned.
mod calendar;
mod live_calendar;
mod live_slots;
pub use live_calendar::project_live_calendar;
pub use live_slots::{ExecutionWindow, LiveAxis, LiveSlots};
mod periods;
pub use calendar::{
    Calendar, CalendarEvidence, CalendarProof, CalendarState, DateProof, LedgerCalendar,
    MarketCalendarEntry,
};
pub(crate) use periods::{domestic_period, logical_date};
pub use periods::{DateRange, FormingReason, PeriodKey, PeriodOutcome, PeriodState, Timeframe};

pub use crate::candle_expectations_core::{
    MarketSession, PartialPolicy, Slot, SlotKind, SlotProvenance,
};
use crate::candle_expectations_core::{
    boundary_fixed_start_with_step, clock_label, parse_loaded_expectation_contract,
    resolve_expected_slots, Accumulator, Declaration, PartialRule,
};
use crate::calendar_contract::{hash, Contract, Window};
use anyhow::{bail, Context, Result};
#[cfg(test)]
use chrono::DateTime;
use chrono::{Duration, NaiveDate};
use chrono_tz::{Asia::Seoul, Tz};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SlotOutcome {
    Available {
        slots: Vec<Slot>,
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

/// Construct once per evaluation snapshot. No process-local timezone or clock
/// is read; as_of/grace are explicit inputs and the calendar can be injected.
pub struct ExpectationEngine<C> {
    calendar: C,
    contract: Contract,
    declarations: BTreeMap<String, Vec<Declaration>>,
    partial_rules: Vec<PartialRule>,
    fixture_sha256: String,
    grace_seconds: i64,
}
impl ExpectationEngine<LedgerCalendar> {
    pub fn load(data_root: &Path, grace_seconds: u32) -> Result<Self> {
        let dir = crate::calendar_contract::contract_dir();
        let contract = Contract::from_dir(&dir)?;
        let calendar = LedgerCalendar::load(data_root, contract)?;
        Self::with_calendar(calendar, &dir, grace_seconds)
    }
}
impl<C> ExpectationEngine<C> {
    pub fn with_calendar(calendar: C, dir: &Path, grace_seconds: u32) -> Result<Self> {
        Self::with_loaded_calendar(calendar, dir, Contract::from_dir(dir)?, grace_seconds)
    }
    pub(crate) fn with_loaded_calendar(
        calendar: C,
        dir: &Path,
        contract: Contract,
        grace_seconds: u32,
    ) -> Result<Self> {
        let raw = fs::read(dir.join("candle-slot-contract.json"))?;
        let fixture_raw = fs::read(dir.join("candle-slot-fixtures.json"))?;
        let loaded = parse_loaded_expectation_contract(&raw, &fixture_raw, &contract)?;
        Ok(Self {
            calendar,
            contract,
            declarations: loaded.declarations,
            partial_rules: loaded.partial_rules,
            fixture_sha256: loaded.fixture_sha256,
            grace_seconds: i64::from(grace_seconds),
        })
    }
    fn proof(&self, dates: Vec<DateProof>) -> CalendarEvidence {
        CalendarEvidence::new(&self.contract.sha256, &self.fixture_sha256, dates)
    }

}
impl<C: Calendar> ExpectationEngine<C> {
    pub fn expected_slots(
        &self,
        market_session: &str,
        trading_date: NaiveDate,
        interval: &str,
    ) -> Result<SlotOutcome> {
        let step = minute_step(interval)?;
        resolve_expected_slots(
            market_session,
            |s| self.day(s, trading_date, true),
            |d| d.open(),
            |d| d.proofs(),
            |p| self.proof(p),
            |s, d| self.assemble_slots(s, trading_date, step, &d.entries),
        )
    }

    fn assemble_slots(
        &self, session: MarketSession, trading_date: NaiveDate, step: i64,
        entries: &[MarketCalendarEntry],
    ) -> Result<Vec<Slot>> {
        let windows = entries.iter().filter(|e| e.state.is_open())
            .map(|entry| Ok((entry.venue.clone(), self.effective_windows(entry)?)))
            .collect::<Result<Vec<_>>>()?;
        self.assemble_windows(session, trading_date, step, &windows)
    }

}

impl<C> ExpectationEngine<C> {
    // Shared arithmetic for calendar windows and contract-only received-row projection.
    fn assemble_windows(
        &self, session: MarketSession, trading_date: NaiveDate, step: i64,
        windows_by_venue: &[(String, Vec<Window>)],
    ) -> Result<Vec<Slot>> {
        let mut labels: BTreeMap<i64, Accumulator> = BTreeMap::new();
        for (venue, windows) in windows_by_venue {
            let axis = if session.market() == "us" { "us" } else { venue.as_str() };
            let mut axis_labels = BTreeMap::new();
            for w in windows
                .iter()
                .filter(|w| session.window_matches(&w.code) && w.emission != "None")
            {
                let d = self.declarations[axis]
                    .iter()
                    .find(|d| d.code == w.code)
                    .context("missing declaration")?;
                if d.merge_target.is_some() {
                    continue;
                }
                let start = local_epoch(trading_date, w.start, session.zone())?;
                let end = local_epoch(trading_date, w.end, session.zone())?;
                let provenance = SlotProvenance {
                    venue: venue.clone(),
                    window_ref: d
                        .source_window_ref
                        .clone()
                        .unwrap_or_else(|| w.code.clone()),
                    emission: w.emission.clone(),
                    provider: None,
                };
                for label in start.div_euclid(step)..=(end - 1).div_euclid(step) {
                    let ts = label * step;
                    let mut acc = Accumulator::default();
                    acc.provenance.push(provenance.clone());
                    if w.emission == "Continuous" {
                        let a = start.max(ts);
                        let b = end.min(ts + step);
                        acc.coverage.push((a, b));
                        if b == end && b - a < step {
                            for rule in self.partial_rules.iter().filter(|r| {
                                r.venue == *venue
                                    && r.window_ref == w.code
                                    && i64::from(r.interval_minutes) * 60 == step
                            }) {
                                // A provider merge is proved only at the observed clock boundary;
                                // an early close with a different print does not inherit it.
                                let proved =
                                    rule.merge_destination_label.as_ref().is_none_or(|label| {
                                        windows.iter().any(|p| {
                                            p.emission == "SinglePrintAtBoundary"
                                                && clock_label(p.start) == *label
                                        })
                                    });
                                if proved && b - a == rule.covered_seconds {
                                    acc.policies.insert(rule.provider.clone(), rule.policy);
                                }
                            }
                        }
                    } else {
                        acc.print_at = Some(start);
                    }
                    if axis_labels.insert(ts, acc).is_some() {
                        bail!("contract_error: duplicate effective slot");
                    }
                }
            }
            // Exchange opening print is merged only through N1's validated relationship.
            for d in &self.declarations[axis] {
                let Some(target) = &d.merge_target else {
                    continue;
                };
                let Some(print) = windows.iter().find(|w| w.code == d.code) else {
                    continue;
                };
                let Some(continuous) = windows.iter().find(|w| &w.code == target) else {
                    bail!("contract_error: effective merge target absent");
                };
                if print.start != continuous.start {
                    bail!("contract_error: effective merge boundaries differ");
                }
                let ts =
                    local_epoch(trading_date, print.start, session.zone())?.div_euclid(step) * step;
                if let Some(acc) = axis_labels.get_mut(&ts) {
                    acc.provenance.push(SlotProvenance {
                        venue: venue.clone(),
                        window_ref: d.source_window_ref.clone().context("auction source")?,
                        emission: "SinglePrintAtBoundary".into(),
                        provider: None,
                    });
                }
            }
            // Retained LS 15m/30m fixture: closing print carries continuous tail.
            // Keep the partial slot (optional only for that provider), and label
            // the merged print at its boundary with two provenance components.
            let tails: Vec<_> = axis_labels
                .values()
                .filter(|a| a.coverage.len() == 1)
                .flat_map(|a| {
                    a.policies
                        .iter()
                        .filter(|(_, p)| **p == PartialPolicy::OptionalOrMerged)
                        .map(|(provider, _)| (provider.clone(), a.provenance[0].clone()))
                })
                .collect();
            for (provider, mut provenance) in tails {
                for rule in self.partial_rules.iter().filter(|r| {
                    r.provider == provider
                        && r.venue == *venue
                        && r.window_ref == provenance.window_ref
                        && i64::from(r.interval_minutes) * 60 == step
                }) {
                    let Some(label) = &rule.merge_destination_label else {
                        continue;
                    };
                    if let Some(print) = windows.iter().find(|p| {
                        p.emission == "SinglePrintAtBoundary" && clock_label(p.start) == *label
                    }) {
                        let ts = local_epoch(trading_date, print.start, session.zone())?
                            .div_euclid(step)
                            * step;
                        if let Some(acc) = axis_labels.get_mut(&ts) {
                            provenance.provider = Some(provider.clone());
                            acc.provenance.push(provenance.clone());
                        }
                    }
                }
            }
            // Cross-venue UN overlaps are unioned. Intravenue collisions above
            // remain errors; integrated prices cannot identify execution venue.
            for (ts, acc) in axis_labels {
                labels.entry(ts).or_default().extend(acc);
            }
        }
        let slots = labels
            .into_iter()
            .map(|(ts, acc)| acc.finish(ts, step, self.grace_seconds))
            .collect();
        Ok(slots)
    }

}

impl<C: Calendar> ExpectationEngine<C> {
    fn effective_windows(&self, entry: &MarketCalendarEntry) -> Result<Vec<Window>> {
        crate::domestic_session_contract::effective_windows(
            &self.contract,
            entry,
            crate::official_calendar::windows,
        )
    }
}

fn minute_step(interval: &str) -> Result<i64> {
    match interval {
        "1m" => Ok(60),
        "3m" => Ok(180),
        "5m" => Ok(300),
        "15m" => Ok(900),
        "30m" => Ok(1800),
        _ => bail!("contract_error: expected_slots accepts 1m/3m/5m/15m/30m only"),
    }
}
fn local_epoch(date: NaiveDate, seconds: i64, zone: Tz) -> Result<i64> {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let shifted = if days == 0 && seconds >= 0 {
        date
    } else {
        date.checked_add_signed(Duration::days(days))
            .context("date overflow")?
    };
    let seconds = u32::try_from(day_seconds).context("date overflow")?;
    crate::util::local_epoch(shifted, seconds, zone)
        .context("ambiguous_or_nonexistent_boundary")
}
/// Pure normalization contract, intentionally not connected to ingestion or
/// existing rows. `previous_end` must be from the same continuous window.
/// SinglePrint/provider-merged auction rows use their boundary without calling
/// this helper. With no previous row, use the declared bucket boundary.
/// Returned coverage start is distinct from its bucket label when
/// a window opens at sub-minute precision (NXT main 09:00:30).
pub fn boundary_fixed_start(
    label: i64,
    interval: &str,
    window_start: i64,
    previous_end: Option<i64>,
) -> Result<i64> {
    boundary_fixed_start_with_step(label, minute_step(interval)?, window_start, previous_end)
}

#[cfg(test)]
pub(crate) mod tests;
