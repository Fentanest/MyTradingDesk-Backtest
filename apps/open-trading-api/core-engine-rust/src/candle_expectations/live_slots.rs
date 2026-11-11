//! U11 live display uses one calendar generation without weakening official C.
//! The outer envelope comes from effective execution windows, never slot floors
//! or a second clock table. Unknown on either UN axis prohibits a fabricated grid.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveAxis {
    pub venue: String,
    pub state: String,
    pub basis: Option<String>,
    pub proof_id: Option<String>,
    pub boundary_proof_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecutionWindow {
    pub venue: String,
    pub window_ref: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub emission: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveSlots {
    pub calendar_state: String,
    pub calendar_basis: Option<String>,
    pub calendar_proof: CalendarEvidence,
    pub calendar_axes: Vec<LiveAxis>,
    pub start_ts: Option<i64>,
    pub end_ts: Option<i64>,
    pub slots: Vec<Slot>,
    pub execution_windows: Vec<ExecutionWindow>,
    pub reason: Option<String>,
}
impl<C: Calendar> ExpectationEngine<C> {
    pub fn expected_live_slots(
        &self,
        market_session: &str,
        trading_date: NaiveDate,
        interval: &str,
    ) -> Result<LiveSlots> {
        let session = MarketSession::parse(market_session)?;
        let step = minute_step(interval)?;
        let venues: &[&str] = match session {
            MarketSession::J => &["krx"],
            MarketSession::Nx => &["nxt"],
            MarketSession::Un => &["krx", "nxt"],
            _ => bail!("live display requires KR axis"),
        };
        let mut entries = Vec::new();
        let mut axes = Vec::new();
        let mut reason = None;
        for venue in venues {
            let entry = self
                .calendar
                .entry("kr", venue, trading_date)
                .and_then(|e| {
                    if e.market != "kr"
                        || e.venue != *venue
                        || e.date != trading_date.format("%Y%m%d").to_string()
                    {
                        bail!("calendar_coordinate_mismatch");
                    }
                    crate::calendar_rules::validate_live_entry(&self.contract, &e)?;
                    Ok(e)
                });
            match entry {
                Ok(e) => {
                    axes.push(LiveAxis {
                        venue: (*venue).into(),
                        state: if e.state.is_open() {
                            "KnownOpen"
                        } else {
                            "KnownClosed"
                        }
                        .into(),
                        basis: Some(e.state.basis().into()),
                        proof_id: Some(e.proof.proof_id.clone()),
                        boundary_proof_id: e
                            .boundary_overrides
                            .as_ref()
                            .map(|b| b.boundary_proof_id.clone()),
                    });
                    entries.push(e);
                }
                Err(e) => {
                    reason = Some(e.to_string());
                    axes.push(LiveAxis {
                        venue: (*venue).into(),
                        state: "Unknown".into(),
                        basis: None,
                        proof_id: None,
                        boundary_proof_id: None,
                    });
                }
            }
        }
        let mut result = LiveSlots {
            calendar_state: "Unknown".into(),
            calendar_basis: None,
            calendar_proof: self.proof(entries.iter().map(DateProof::from).collect()),
            calendar_axes: axes,
            start_ts: None,
            end_ts: None,
            slots: vec![],
            execution_windows: vec![],
            reason,
        };
        if result.reason.is_some() {
            return Ok(result);
        }
        let first = entries[0].state.basis();
        result.calendar_basis = Some(
            if entries.iter().all(|e| e.state.basis() == first) {
                first
            } else {
                "mixed"
            }
            .into(),
        );
        for entry in entries.iter().filter(|e| e.state.is_open()) {
            for window in self
                .effective_windows(entry)?
                .into_iter()
                .filter(|w| w.emission != "None")
            {
                let start = local_epoch(trading_date, window.start, Seoul)?;
                let end = if window.emission == "SinglePrintAtBoundary" {
                    start
                } else {
                    local_epoch(trading_date, window.end, Seoul)?
                };
                result.start_ts = Some(result.start_ts.map_or(start, |v| v.min(start)));
                result.end_ts = Some(result.end_ts.map_or(end, |v| v.max(end)));
                result.execution_windows.push(ExecutionWindow {
                    venue: entry.venue.clone(),
                    window_ref: window.code,
                    start_ts: start,
                    end_ts: end,
                    emission: window.emission,
                });
            }
        }
        result.slots = self.assemble_slots(session, trading_date, step, &entries)?;
        result.calendar_state = if result.slots.is_empty() {
            "KnownClosed"
        } else {
            "KnownOpen"
        }
        .into();
        if result.slots.is_empty() {
            result.start_ts = None;
            result.end_ts = None;
        }
        Ok(result)
    }
}

impl Calendar for std::sync::Arc<crate::data_integrity_ledger::live_snapshot::LiveSnapshot> {
    fn entry(&self, market: &str, venue: &str, date: NaiveDate) -> Result<MarketCalendarEntry> {
        self.as_ref()
            .entry(market, venue, &date.format("%Y%m%d").to_string())
    }
}


impl<C> ExpectationEngine<C> {
    /// Existing session boundaries for projecting received rows. These internal
    /// slots are not calendar expectations or proof and must not be published as such.
    pub(crate) fn session_live_slots(&self, market_session: &str, date: NaiveDate, interval: &str) -> Result<LiveSlots> {
        let session = MarketSession::parse(market_session)?;
        let venues: &[&str] = match session {
            MarketSession::J => &["krx"], MarketSession::Nx => &["nxt"], MarketSession::Un => &["krx","nxt"],
            _ => bail!("live display requires KR axis"),
        };
        let windows = venues.iter().map(|venue| Ok(((*venue).to_string(),self.contract.date_windows(venue,&date.format("%Y%m%d").to_string())?)))
            .collect::<Result<Vec<_>>>()?;
        let slots = self.assemble_windows(session,date,minute_step(interval)?,&windows)?;
        let mut execution_windows = Vec::new();
        for (venue, windows) in &windows {
            for window in windows.iter().filter(|w| w.emission != "None") {
                let start_ts = local_epoch(date,window.start,Seoul)?;
                execution_windows.push(ExecutionWindow { venue:venue.clone(),window_ref:window.code.clone(),start_ts,
                    end_ts:if window.emission == "SinglePrintAtBoundary" {start_ts} else {local_epoch(date,window.end,Seoul)?},emission:window.emission.clone() });
            }
        }
        Ok(LiveSlots {
            calendar_state:"Unknown".into(),calendar_basis:None,
            calendar_proof:CalendarEvidence {candle_slot_contract_sha256:String::new(),provider_fixture_sha256:String::new(),proof_id:String::new(),dates:vec![]},
            calendar_axes:venues.iter().map(|venue|LiveAxis {venue:(*venue).into(),state:"Unknown".into(),basis:None,proof_id:None,boundary_proof_id:None}).collect(),
            start_ts:None,end_ts:None,slots,execution_windows,reason:Some("calendar_unavailable".into()),
        })
    }
}
