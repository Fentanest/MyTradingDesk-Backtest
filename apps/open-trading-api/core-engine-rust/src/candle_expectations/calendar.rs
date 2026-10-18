//! Read-only N1 snapshot adapter. Reopening the entire ledger for each day of a
//! yearly period was rejected. Cutover and proof validation remain N1-owned.
use super::*;
use crate::data_integrity_ledger::{load_market_calendar, validate_boundary};
pub use crate::data_integrity_ledger::{CalendarProof, CalendarState, MarketCalendarEntry};

/// NXT's opening date is part of the existing N1 cutover contract.
pub(super) fn nxt_launch_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 3, 4).unwrap()
}

/// Inject a deterministic authority for backtests; never infer open weekdays.
pub trait Calendar {
    fn entry(&self, market: &str, venue: &str, date: NaiveDate) -> Result<MarketCalendarEntry>;
    /// Settlement may use a rule schedule, but it cannot establish a trading day
    /// or certify historical minute boundaries.
    fn settlement_entry(&self, date: &MarketCalendarEntry) -> Result<MarketCalendarEntry> {
        Ok(date.clone())
    }
}

pub struct LedgerCalendar {
    entries: BTreeMap<(String, String, NaiveDate), MarketCalendarEntry>,
    contract: Contract,
    cutoff: Option<NaiveDate>,
    official_mode: bool,
    rule_error: Option<String>,
    rules: BTreeMap<(String, String, String), MarketCalendarEntry>,
}
impl LedgerCalendar {
    pub(crate) fn first_date(&self, market: &str, venue: &str) -> Option<NaiveDate> {
        self.entries
            .keys()
            .filter(|(m, v, _)| m == market && v == venue)
            .map(|(_, _, d)| *d)
            .min()
    }

    pub fn load(data_root: &Path, contract: Contract) -> Result<Self> {
        let ledger = load_market_calendar(data_root.to_str().context("data root encoding")?)?;
        Self::from_ledger(data_root, contract, &ledger)
    }

    /// Reuse a validated caller snapshot, including the existing cutover/rule authority.
    pub(crate) fn from_ledger(
        data_root: &Path,
        contract: Contract,
        ledger: &crate::data_integrity_ledger::MarketCalendarLedger,
    ) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for entry in ledger.entries.iter().cloned() {
            let date = NaiveDate::parse_from_str(&entry.date, "%Y%m%d")?;
            if entries
                .insert((entry.market.clone(), entry.venue.clone(), date), entry)
                .is_some()
            {
                bail!("duplicate calendar date");
            }
        }
        let cutoff = crate::calendar_contract::load_cutover(data_root)
            .ok()
            .and_then(|c| NaiveDate::parse_from_str(&c.watermark, "%Y%m%d").ok());
        let mut rules = BTreeMap::new();
        let rule_error = crate::calendar_rules::collect_rule_projection(data_root, &mut rules)
            .err()
            .map(|e| format!("krx_rule_schedule_unverified: {e}"));
        if rule_error.is_some() {
            rules.clear();
        }
        Ok(Self {
            entries,
            contract,
            cutoff,
            official_mode: crate::official_calendar::binding(data_root).is_ok(),
            rules,
            rule_error,
        })
    }
}
impl Calendar for LedgerCalendar {
    fn settlement_entry(&self, date: &MarketCalendarEntry) -> Result<MarketCalendarEntry> {
        if crate::calendar_rules::needs_rule_schedule(date) {
            if let Some(error) = &self.rule_error {
                bail!("{error}");
            }
        }
        Ok(crate::calendar_rules::schedule_entry(date, &self.rules).clone())
    }
    fn entry(&self, market: &str, venue: &str, date: NaiveDate) -> Result<MarketCalendarEntry> {
        let entry = self
            .entries
            .get(&(market.into(), venue.into(), date))
            .context("calendar_unverified")?;
        if venue == "nxt" && !crate::official_calendar::import::tagged(entry)
            && !self.official_mode && self.cutoff.is_none_or(|c| date > c) {
            bail!("nxt_calendar_unready");
        }
        if !(entry.state.is_confirmed() || crate::official_calendar::admitted(entry))
            || entry.proof.proof_id.is_empty()
            || venue == "nxt" && self.official_mode && !crate::official_calendar::admitted(entry)
        {
            bail!("calendar_unverified");
        }
        validate_boundary(&self.contract, entry)?;
        Ok(entry.clone())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateProof {
    pub market: String,
    pub venue: String,
    pub date: NaiveDate,
    pub proof_id: String,
    pub boundary_proof_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarEvidence {
    pub candle_slot_contract_sha256: String,
    pub provider_fixture_sha256: String,
    pub proof_id: String,
    pub dates: Vec<DateProof>,
}
impl CalendarEvidence {
    pub(super) fn new(contract_sha: &str, fixture_sha: &str, mut dates: Vec<DateProof>) -> Self {
        dates.sort();
        dates.dedup();
        let bytes = serde_json::to_vec(&(contract_sha, fixture_sha, &dates))
            .expect("scalar proof serialization");
        Self {
            candle_slot_contract_sha256: contract_sha.into(),
            provider_fixture_sha256: fixture_sha.into(),
            proof_id: hash(&bytes),
            dates,
        }
    }
}
impl From<&MarketCalendarEntry> for DateProof {
    fn from(e: &MarketCalendarEntry) -> Self {
        Self {
            market: e.market.clone(),
            venue: e.venue.clone(),
            date: NaiveDate::parse_from_str(&e.date, "%Y%m%d").expect("validated calendar date"),
            proof_id: e.proof.proof_id.clone(),
            boundary_proof_id: e
                .boundary_overrides
                .as_ref()
                .map(|b| b.boundary_proof_id.clone()),
        }
    }
}

pub(super) struct Day {
    pub entries: Vec<MarketCalendarEntry>,
    pub settlement_entries: Vec<MarketCalendarEntry>,
}
impl Day {
    pub fn open(&self) -> bool {
        self.entries.iter().any(|e| e.state.is_open())
    }
    pub fn proofs(&self) -> Vec<DateProof> {
        self.entries
            .iter()
            .chain(&self.settlement_entries)
            .map(DateProof::from)
            .collect()
    }
}

impl<C: Calendar> ExpectationEngine<C> {
    pub(super) fn day(
        &self,
        session: MarketSession,
        date: NaiveDate,
        boundaries: bool,
    ) -> Result<Day> {
        let venues: &[&str] = match session {
            MarketSession::J => &["krx"],
            MarketSession::Nx => &["nxt"],
            MarketSession::Un if date < nxt_launch_date() => &["krx"],
            MarketSession::Un => &["krx", "nxt"],
            _ => &["regular"],
        };
        let mut entries = Vec::new();
        let mut settlement_entries = Vec::new();
        for venue in venues {
            let e = self
                .calendar
                .entry(session.market(), venue, date)
                .map_err(|err| {
                    if session == MarketSession::Un && err.to_string() == "calendar_unverified" {
                        anyhow::anyhow!("unified_calendar_incomplete")
                    } else {
                        err
                    }
                })?;
            if e.market != session.market()
                || e.venue != *venue
                || e.date != date.format("%Y%m%d").to_string()
            {
                bail!("calendar_coordinate_mismatch");
            }
            if !(e.state.is_confirmed() || crate::official_calendar::admitted(&e))
                || e.proof.proof_id.is_empty()
            {
                bail!(if session == MarketSession::Un {
                    "unified_calendar_incomplete"
                } else {
                    "calendar_unverified"
                });
            }
            if boundaries && crate::official_calendar::import::tagged(&e) {
                if let Some(p) = &e.proof.official {
                    if p.entry["projection"]["unverified_windows"].as_array().is_some_and(|ws|
                        ws.iter().any(|w| session.window_matches(w.as_str().unwrap_or("")))) {
                        bail!("boundary_history_unverified");
                    }
                }
            }
            // Injected authorities must obey the same N1 boundary proof contract.
            validate_boundary(&self.contract, &e)?;
            if boundaries && crate::official_calendar::tagged(&e) && e.state.is_open() {
                crate::official_calendar::windows(&e, &self.contract)?;
            } else if boundaries
                && e.state == CalendarState::ConfirmedOpen
                && e.boundary_overrides.is_none()
                && *venue != "nxt"
            {
                bail!("boundary_history_unverified");
            }

            if !boundaries && e.state.is_open() && !crate::official_calendar::tagged(&e) {
                let schedule = self.calendar.settlement_entry(&e)?;
                if schedule.market != e.market
                    || schedule.venue != e.venue
                    || schedule.date != e.date
                    || !schedule.state.is_open()
                {
                    bail!("calendar_coordinate_mismatch");
                }
                crate::calendar_rules::validate_live_entry(&self.contract, &schedule)?;
                settlement_entries.push(schedule);
            }
            entries.push(e);
        }
        Ok(Day {
            entries,
            settlement_entries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_nxt_watermark_rejects_even_a_present_future_closed_date() {
        let mut fixture: Vec<MarketCalendarEntry> = serde_json::from_str(include_str!(
            "../../../contracts/fixtures/nxt-calendar/boundary-fixtures.json"
        ))
        .unwrap();
        let mut entry = fixture.remove(0);
        entry.boundary_overrides = None;
        entry.state = CalendarState::ConfirmedClosed;
        let cutoff = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
        let mut entries = BTreeMap::new();
        for date in [cutoff, cutoff.succ_opt().unwrap()] {
            entry.date = date.format("%Y%m%d").to_string();
            entries.insert(("kr".into(), "nxt".into(), date), entry.clone());
        }
        let reader = LedgerCalendar {
            rule_error: None,
            entries,
            contract: Contract::load().unwrap(),
            cutoff: Some(cutoff),
            official_mode: false,
            rules: BTreeMap::new(),
        };
        assert_eq!(
            reader.entry("kr", "nxt", cutoff).unwrap().state,
            CalendarState::ConfirmedClosed
        );
        assert_eq!(
            reader
                .entry("kr", "nxt", cutoff.succ_opt().unwrap())
                .unwrap_err()
                .to_string(),
            "nxt_calendar_unready"
        );
        let date = cutoff.succ_opt().unwrap();
        let engine =
            ExpectationEngine::with_calendar(reader, &crate::calendar_contract::contract_dir(), 0)
                .unwrap();
        let result = engine
            .expected_periods(
                "NX",
                "nxt",
                "D",
                DateRange {
                    start: date,
                    end: date,
                    as_of: date.and_hms_opt(23, 0, 0).unwrap().and_utc(),
                },
            )
            .unwrap();
        assert!(matches!(crate::candle_due::Decision::from_outcome(result),
            crate::candle_due::Decision::BoundaryWaitCalendar { reason } if reason == "nxt_calendar_unready"));
    }
}
