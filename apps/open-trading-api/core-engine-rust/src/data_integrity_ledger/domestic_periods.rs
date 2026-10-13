//! U28-A: domestic W/M/Y logical dates and existing N2 calendar evidence.
//! A holiday label is not an open day. Verify the complete containing bucket,
//! with NXT cutover and unified component evidence, before claiming completion.
use super::*;
use crate::candle_expectations::{
    DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState, Timeframe,
};

pub(crate) struct Authority {
    engine: ExpectationEngine<LedgerCalendar>,
    venue: String,
    timeframe: String,
    coverage_start: NaiveDate,
}

impl Authority {
    pub(crate) fn new(
        root: &str,
        calendar: &MarketCalendarLedger,
        asset: &str,
        market: &str,
        venue: &str,
        timeframe: &str,
    ) -> Result<Option<Self>> {
        if !matches!(asset, "equity_kr" | "index_kr")
            || !crate::candle_expectations::domestic_period(market, venue, timeframe)
        {
            return Ok(None);
        }
        let contract = Contract::load()?;
        let snapshot = LedgerCalendar::from_ledger(Path::new(root), contract, calendar)?;
        let axis = if venue == "unified" { "krx" } else { venue };
        let coverage_start = snapshot
            .first_date(market, axis)
            .ok_or_else(|| anyhow!("market calendar proof axis absent for {market}:{axis}"))?;
        let engine =
            ExpectationEngine::with_calendar(snapshot, &calendar_contract::contract_dir(), 0)?;
        Ok(Some(Self {
            engine,
            venue: venue.into(),
            timeframe: timeframe.into(),
            coverage_start,
        }))
    }

    pub(crate) fn proof(&self, date: &str, now: DateTime<Utc>) -> Result<(bool, String)> {
        let date = NaiveDate::parse_from_str(&date.replace('-', ""), "%Y%m%d")?;
        let (_, end) = Timeframe::parse(&self.timeframe)?.bounds(date)?;
        // Preserve the existing historical coverage exception only when the
        // whole bucket precedes authority; an overlapping hole is not exempt.
        if end < self.coverage_start {
            return Ok((false, CALENDAR_BEFORE_COVERAGE.into()));
        }
        let session = match self.venue.as_str() {
            "krx" => "J",
            "nxt" => "NX",
            _ => "UN",
        };
        match self.engine.expected_periods(
            session,
            &self.venue,
            &self.timeframe,
            DateRange {
                start: date,
                end: date,
                as_of: now,
            },
        )? {
            PeriodOutcome::Available {
                periods,
                calendar_proof,
            } => Ok((
                periods.len() == 1 && periods[0].state == PeriodState::Closed,
                calendar_proof.proof_id,
            )),
            PeriodOutcome::KnownClosed { calendar_proof } => Ok((false, calendar_proof.proof_id)),
            // Calendar uncertainty belongs to this bucket, not to the entire
            // WAL image or reconciliation. Existing consumers reject this namespace.
            PeriodOutcome::Unavailable { reason, .. } => Ok((
                false,
                format!("unavailable:domestic_period_calendar_{reason}"),
            )),
        }
    }
}

pub(super) fn uses_bucket(key: &SeriesKey) -> bool {
    matches!(key.asset.as_str(), "equity_kr" | "index_kr")
        && crate::candle_expectations::domestic_period(&key.market, &key.venue, &key.timeframe)
}

pub(super) fn date_key(key: &SeriesKey, date: &str) -> Result<String> {
    if !uses_bucket(key) {
        return Ok(date.into());
    }
    let parsed = NaiveDate::parse_from_str(date, "%Y%m%d")?;
    Ok(
        crate::candle_expectations::logical_date(&key.market, &key.venue, &key.timeframe, parsed)
            .format("%Y%m%d")
            .to_string(),
    )
}

pub(super) fn intersects(
    key: &SeriesKey,
    date: &str,
    start: &str,
    end: Option<&str>,
) -> Result<bool> {
    Ok(date >= date_key(key, start)?.as_str()
        && end
            .map(|end| date_key(key, end).map(|end| date <= end.as_str()))
            .transpose()?
            .unwrap_or(true))
}
