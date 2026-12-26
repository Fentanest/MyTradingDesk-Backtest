//! Pure shared core for candle expectation slots and official period keys
//! (D578-XCORE-RUST-005). Byte-identical between WTS and BT with zero external I/O.

use crate::calendar_contract::{hash, Contract};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use chrono_tz::{America::New_York, Asia::Seoul, Tz};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum MarketSession {
    #[serde(rename = "J")]
    J,
    #[serde(rename = "NX")]
    Nx,
    #[serde(rename = "UN")]
    Un,
    #[serde(rename = "daytime")]
    Daytime,
    #[serde(rename = "premarket")]
    Premarket,
    #[serde(rename = "regular")]
    Regular,
    #[serde(rename = "after")]
    After,
}

impl MarketSession {
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "J" => Self::J,
            "NX" => Self::Nx,
            "UN" => Self::Un,
            "daytime" => Self::Daytime,
            "premarket" => Self::Premarket,
            "regular" => Self::Regular,
            "after" => Self::After,
            _ => bail!("contract_error: unknown market_session"),
        })
    }

    pub(crate) fn market(self) -> &'static str {
        if matches!(self, Self::J | Self::Nx | Self::Un) {
            "kr"
        } else {
            "us"
        }
    }

    pub(crate) fn zone(self) -> Tz {
        if self.market() == "kr" {
            Seoul
        } else {
            New_York
        }
    }

    pub(crate) fn window_matches(self, code: &str) -> bool {
        match self {
            Self::Daytime => code.starts_with("daytime_"),
            Self::Premarket => code == "premarket",
            Self::Regular => code == "regular",
            Self::After => code == "after",
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PartialPolicy {
    Required,
    OptionalOrMerged,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SlotKind {
    Full,
    Partial {
        covered_seconds: i64,
        window_ref: String,
    },
    SinglePrint {
        window_ref: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct SlotProvenance {
    pub venue: String,
    pub window_ref: String,
    pub emission: String,
    /// None is exchange declaration provenance; Some is provider-only merging.
    pub provider: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Slot {
    pub ts: i64,
    /// Coverage end for session-derived slots, bucket end for native US long bars.
    pub ts_end: i64,
    pub kind: SlotKind,
    pub provenance: Vec<SlotProvenance>,
    pub provider_partial_policies: BTreeMap<String, PartialPolicy>,
    /// Caller-configured formation grace. N9 decides whether actual rows exist.
    pub settled_at: i64,
}

impl Slot {
    pub fn partial_policy(&self, provider: &str) -> PartialPolicy {
        self.provider_partial_policies
            .get(provider)
            .copied()
            .unwrap_or(PartialPolicy::Required)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Declaration {
    pub(crate) code: String,
    pub(crate) source_window_ref: Option<String>,
    pub(crate) merge_target: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PartialRule {
    pub(crate) provider: String,
    pub(crate) venue: String,
    pub(crate) window_ref: String,
    pub(crate) interval_minutes: u32,
    pub(crate) edge: String,
    pub(crate) covered_seconds: i64,
    pub(crate) policy: PartialPolicy,
    pub(crate) merge_destination_label: Option<String>,
}

pub(crate) struct LoadedExpectationContract {
    pub(crate) declarations: BTreeMap<String, Vec<Declaration>>,
    pub(crate) partial_rules: Vec<PartialRule>,
    pub(crate) fixture_sha256: String,
}

pub(crate) fn parse_loaded_expectation_contract(
    raw: &[u8],
    fixture_raw: &[u8],
    contract: &Contract,
) -> Result<LoadedExpectationContract> {
    if hash(raw) != contract.sha256 {
        bail!("contract changed during load");
    }
    let value: Value = serde_json::from_slice(raw)?;
    let declarations = serde_json::from_value(value["candle_slot_windows"].clone())?;
    let fixture: Value = serde_json::from_slice(fixture_raw)?;
    if fixture["candle_slot_contract_sha256"] != contract.sha256 {
        bail!("fixture_contract_mismatch");
    }
    let partial_rules: Vec<PartialRule> = serde_json::from_value(
        fixture["fixture_results"]["partial_emission"]["observed_policies"].clone(),
    )?;
    for r in &partial_rules {
        if !contract.axes.get(&r.venue).is_some_and(|ws| {
            ws.iter()
                .any(|w| w.code == r.window_ref && w.emission == "Continuous")
        }) || !matches!(r.interval_minutes, 1 | 3 | 5 | 15 | 30)
            || r.covered_seconds <= 0
            || r.covered_seconds >= i64::from(r.interval_minutes) * 60
            || r.edge != "close"
            || r.provider.is_empty()
            || (r.policy == PartialPolicy::OptionalOrMerged
                && r.merge_destination_label.is_none())
        {
            bail!("invalid fixture partial rule");
        }
    }
    Ok(LoadedExpectationContract {
        declarations,
        partial_rules,
        fixture_sha256: hash(fixture_raw),
    })
}

pub(crate) fn resolve_expected_slots<D, FDay, FOpen, FProofs, FProof, FAssemble>(
    market_session: &str,
    fetch_day: FDay,
    is_open: FOpen,
    day_proofs: FProofs,
    make_proof: FProof,
    assemble: FAssemble,
) -> Result<crate::candle_expectations::SlotOutcome>
where
    FDay: FnOnce(MarketSession) -> Result<D>,
    FOpen: FnOnce(&D) -> bool,
    FProofs: FnOnce(&D) -> Vec<crate::candle_expectations::DateProof>,
    FProof: Fn(
        Vec<crate::candle_expectations::DateProof>,
    ) -> crate::candle_expectations::CalendarEvidence,
    FAssemble: FnOnce(MarketSession, &D) -> Result<Vec<Slot>>,
{
    let session = MarketSession::parse(market_session)?;
    let day = match fetch_day(session) {
        Ok(day) => day,
        Err(e) => {
            return Ok(crate::candle_expectations::SlotOutcome::Unavailable {
                reason: e.to_string(),
                calendar_state: crate::candle_expectations::CalendarState::Unverified,
                proof: make_proof(vec![]),
            })
        }
    };
    let calendar_proof = make_proof(day_proofs(&day));
    if !is_open(&day) {
        return Ok(crate::candle_expectations::SlotOutcome::KnownClosed { calendar_proof });
    }
    let slots = assemble(session, &day)?;
    if slots.is_empty() {
        Ok(crate::candle_expectations::SlotOutcome::KnownClosed { calendar_proof })
    } else {
        Ok(crate::candle_expectations::SlotOutcome::Available {
            slots,
            calendar_proof,
        })
    }
}

pub(crate) fn clock_label(seconds: i64) -> String {
    let s = seconds.rem_euclid(86400);
    format!("{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Pure normalization contract for boundary-fixed bar starts given a validated step.
pub(crate) fn boundary_fixed_start_with_step(
    label: i64,
    step: i64,
    window_start: i64,
    previous_end: Option<i64>,
) -> Result<i64> {
    if window_start >= label || previous_end.is_some_and(|p| p < window_start || p >= label) {
        bail!("contract_error: invalid normalization boundary");
    }
    Ok((label - step)
        .max(window_start)
        .max(previous_end.unwrap_or_else(|| (label - 1).div_euclid(step) * step)))
}

#[derive(Default)]
pub(crate) struct Accumulator {
    pub(crate) coverage: Vec<(i64, i64)>,
    pub(crate) print_at: Option<i64>,
    pub(crate) provenance: Vec<SlotProvenance>,
    pub(crate) policies: BTreeMap<String, PartialPolicy>,
}

impl Accumulator {
    pub(crate) fn extend(&mut self, other: Self) {
        if !self.coverage.is_empty() && !other.coverage.is_empty() {
            let providers: Vec<_> = self
                .policies
                .keys()
                .chain(other.policies.keys())
                .cloned()
                .collect();
            for provider in providers {
                let left = self
                    .policies
                    .get(&provider)
                    .copied()
                    .unwrap_or(PartialPolicy::Required);
                let right = other
                    .policies
                    .get(&provider)
                    .copied()
                    .unwrap_or(PartialPolicy::Required);
                if left == PartialPolicy::Required || right == PartialPolicy::Required {
                    self.policies.insert(provider, PartialPolicy::Required);
                }
            }
        }
        self.coverage.extend(other.coverage);
        self.print_at = self.print_at.max(other.print_at);
        self.provenance.extend(other.provenance);
        for (provider, policy) in other.policies {
            self.policies
                .entry(provider)
                .and_modify(|p| {
                    if policy == PartialPolicy::Required {
                        *p = policy;
                    }
                })
                .or_insert(policy);
        }
    }

    pub(crate) fn finish(mut self, ts: i64, step: i64, grace: i64) -> Slot {
        self.coverage.sort();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (a, b) in self.coverage {
            if let Some(last) = merged.last_mut().filter(|last| a <= last.1) {
                last.1 = last.1.max(b);
            } else {
                merged.push((a, b));
            }
        }
        let covered: i64 = merged.iter().map(|(a, b)| b - a).sum();
        self.provenance.sort();
        self.provenance.dedup();
        let window_ref = self
            .provenance
            .iter()
            .filter(|p| p.emission == "Continuous")
            .map(|p| format!("{}:{}", p.venue, p.window_ref))
            .collect::<Vec<_>>()
            .join("+");
        let kind = if covered == step {
            SlotKind::Full
        } else if covered > 0 {
            SlotKind::Partial {
                covered_seconds: covered,
                window_ref,
            }
        } else {
            SlotKind::SinglePrint {
                window_ref: self
                    .provenance
                    .iter()
                    .filter(|p| p.emission == "SinglePrintAtBoundary")
                    .map(|p| format!("{}:{}", p.venue, p.window_ref))
                    .collect::<Vec<_>>()
                    .join("+"),
            }
        };
        let ts_end = merged
            .last()
            .map(|(_, b)| *b)
            .unwrap_or(ts)
            .max(self.print_at.unwrap_or(ts));
        // A Full union has no partial exemption, even if one component does.
        if matches!(kind, SlotKind::Full) {
            self.policies.clear();
        }
        Slot {
            ts,
            ts_end,
            kind,
            provenance: self.provenance,
            provider_partial_policies: self.policies,
            settled_at: ts_end.saturating_add(grace),
        }
    }
}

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
