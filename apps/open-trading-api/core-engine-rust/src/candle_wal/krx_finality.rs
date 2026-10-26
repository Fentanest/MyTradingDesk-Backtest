//! BT-KR-CLOSE-F1, 2026-10-27: KRX equity observations close at the NEXT
//! official trading day's 20:10 KST refresh. Persist the observation verdict;
//! elapsed wall time cannot promote a stale or contradicted response.
use super::*;
use crate::candle_expectations::{DateRange, ExpectationEngine, PeriodOutcome, PeriodState};
use crate::candle_ingestion::ProviderProof;
use chrono::{DateTime, NaiveDate, Utc};

pub(crate) fn applies(coordinate: &str, period: &str) -> bool {
    coordinate.starts_with("candle-store/krx/") && matches!(period, "D" | "W" | "M" | "Y")
}

pub(super) fn price_differs(a: &Row, b: &Row) -> bool {
    [a.candle.open - b.candle.open, a.candle.high - b.candle.high,
     a.candle.low - b.candle.low, a.candle.close - b.candle.close]
        .iter().any(|d| d.abs() > 0.5)
}

pub(super) fn response_at(root: &str, row: &Row) -> Result<Option<DateTime<Utc>>> {
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
        crate::candle_provenance::path(root, &row.proof_id))?)?;
    Ok(proof.provider_proofs.iter().filter_map(|p|
        DateTime::parse_from_rfc3339(&p.response_at).ok().map(|d| d.with_timezone(&Utc))).min())
}

/// Reuse the same admitted calendar snapshot for bucket end and next open date.
/// Weekdays, weekends and calendar holes are never guessed here.
fn confirmation<C: crate::candle_expectations::Calendar>(
    engine: &ExpectationEngine<C>, period: &str, date: NaiveDate, at: DateTime<Utc>,
) -> Result<Option<(NaiveDate, NaiveDate)>> {
    let range = |d| DateRange { start: d, end: d, as_of: at };
    let PeriodOutcome::Available { periods, .. } = engine.expected_periods("J", "krx", period, range(date))?
    else { return Ok(None) };
    let Some(key) = periods.first().filter(|p| p.state == PeriodState::Closed) else { return Ok(None) };
    let mut next = key.last_trading_date.succ_opt().context("next date overflow")?;
    let today = at.with_timezone(&crate::util::kst_offset()).date_naive();
    while next <= today {
        match engine.expected_periods("J", "krx", "D", range(next))? {
            PeriodOutcome::KnownClosed { .. } => next = next.succ_opt().context("next date overflow")?,
            PeriodOutcome::Available { .. } => {
                let deadline = next.and_hms_opt(20, 10, 0).unwrap().and_utc().timestamp() - 9 * 3600;
                return Ok((at.timestamp() >= deadline).then_some((key.first_trading_date, key.last_trading_date)));
            }
            PeriodOutcome::Unavailable { .. } => return Ok(None),
        }
    }
    Ok(None)
}

pub(crate) fn classify(
    root: &str, coordinate: &str, period: &str, rows: &[Row], pages: &[ProviderProof],
) -> Result<Option<BTreeMap<String, bool>>> {
    if !applies(coordinate, period) || rows.first().is_none_or(|r| r.source != "kis") {
        return Ok(None);
    }
    let engine = ExpectationEngine::load(Path::new(root), 0).ok();
    let at = pages.iter().map(|p| DateTime::parse_from_rfc3339(&p.response_at)
        .ok().map(|t| t.with_timezone(&Utc))).collect::<Option<Vec<_>>>()
        .and_then(|times| times.into_iter().min());
    // Multiple pages/retries may contain a changing value for the same label.
    // Those values must agree before any one of them becomes protected.
    let mut observations: BTreeMap<NaiveDate, Vec<Vec<String>>> = BTreeMap::new();
    for page in pages {
        if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&page.raw_response) {
            if let Some(items) = raw.get("output2").and_then(|v| v.as_array()) {
                for item in items {
                    if let Some(date) = item.get("stck_bsop_date").and_then(|v| v.as_str()) {
                        let values = ["stck_oprc", "stck_hgpr", "stck_lwpr", "stck_clpr", "acml_vol"]
                            .map(|k| item.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()).to_vec();
                        if let Ok(date) = NaiveDate::parse_from_str(date, "%Y%m%d") {
                            let key = crate::candle_ingestion_fetch::index_bucket_start(period, date);
                            observations.entry(key).or_default().push(values);
                        }
                    }
                }
            }
        }
    }
    // Optional contradiction witnesses, not a required minute history and never
    // replacement OHLCV. No-trade / absent minute data do not veto the new clock.
    let minute_coordinate = format!("candle-store/krx/1m/{}", coordinate.rsplit('/').next().unwrap_or(""));
    let minute_path = Path::new(root).join(&minute_coordinate);
    let minutes = if minute_path.exists() { crate::candle_csv::read(&minute_path)? } else { Vec::new() };
    let mut verdicts = BTreeMap::new();
    for row in rows {
        let date = DateTime::from_timestamp(row.candle.ts, 0).context("KRX date")?.date_naive();
        let bounds = match (&engine, at) {
            (Some(engine), Some(at)) => confirmation(engine, period, date, at).ok().flatten(),
            _ => None,
        };
        let stable = observations.get(&crate::candle_ingestion_fetch::index_bucket_start(period, date))
            .is_none_or(|values| values.windows(2).all(|w| w[0] == w[1]));
        let mut confirmed = bounds.is_some() && stable;
        if let Some((first, last)) = bounds {
            let start = first.and_hms_opt(9, 0, 0).unwrap().and_utc().timestamp() - 9 * 3600;
            let end = last.and_hms_opt(15, 30, 0).unwrap().and_utc().timestamp() - 9 * 3600;
            // Observed regular-session prices are contradiction evidence only.
            // No values from these witnesses are ever written into the daily row.
            let left = minutes.partition_point(|m| m.candle.ts < start);
            let right = minutes.partition_point(|m| m.candle.ts <= end);
            let witnesses: Vec<_> = minutes[left..right].iter().filter(|m| {
                let local = DateTime::from_timestamp(m.candle.ts, 0).unwrap().with_timezone(&crate::util::kst_offset());
                use chrono::Timelike;
                let clock = local.hour() * 60 + local.minute();
                m.candle.ts >= start && m.candle.ts <= end && (9*60..=15*60+30).contains(&clock)
                    && !m.proof_id.is_empty() && m.price_basis == "provider_intraday"
            }).collect();
            let opening = witnesses.first().filter(|m| m.candle.ts == start && m.source == "ls"
                || m.candle.ts == start + 60 && m.source == "kis");
            let closing = witnesses.last().filter(|m| m.candle.ts == end);
            if opening.is_some() || closing.is_some() {
                let evidence: Vec<_> = witnesses.iter().map(|r| (*r).clone()).collect();
                crate::candle_provenance::verify(root, &minute_coordinate, &evidence)?;
            }
            if opening.is_some_and(|m| (row.candle.open - m.candle.open).abs() > 0.5)
                || closing.is_some_and(|m| (row.candle.close - m.candle.close).abs() > 0.5)
            { confirmed = false; }
            if opening.is_some() && closing.is_some() {
                let high = witnesses.iter().map(|m| m.candle.high).fold(f64::NEG_INFINITY, f64::max);
                let low = witnesses.iter().map(|m| m.candle.low).fold(f64::INFINITY, f64::min);
                // Partial observations cannot certify extrema; disagreement is
                // held conservatively for review, never used as replacement OHLC.
                if (row.candle.high - high).abs() > 0.5 || (row.candle.low - low).abs() > 0.5 {
                    confirmed = false;
                }
            }
        }
        verdicts.insert(row.content_hash(), confirmed);
    }
    Ok(Some(verdicts))
}

/// Stored provisional periods need a fresh observation once their next trading
/// day refresh is due. Presence alone must not retire W/M/Y from later campaigns.
pub(crate) fn refreshable_provisional(
    root: &str, coordinate: &str, period: &str, now: DateTime<Utc>,
) -> Result<std::collections::BTreeSet<i64>> {
    let mut result = std::collections::BTreeSet::new();
    if !applies(coordinate, period) { return Ok(result); }
    let Ok(engine) = ExpectationEngine::load(Path::new(root), 0) else { return Ok(result) };
    for row in crate::candle_csv::read(&Path::new(root).join(coordinate))? {
        if row.source != "kis" || row.proof_id.is_empty() { continue; }
        let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
            crate::candle_provenance::path(root, &row.proof_id))?)?;
        if proof.krx_finality.as_ref().is_some_and(|v| v.get(&row.content_hash()) == Some(&false)) {
            let date = DateTime::from_timestamp(row.candle.ts, 0).context("KRX period date")?.date_naive();
            if confirmation(&engine, period, date, now)?.is_some() { result.insert(row.candle.ts); }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_expectations::{tests::{MemoryCalendar, entry, engine}, CalendarState};
    use chrono::Datelike;

    #[test]
    fn next_official_trading_day_handles_weekend_holiday_period_end_and_holes() {
        let day = |s| NaiveDate::parse_from_str(s, "%Y%m%d").unwrap();
        let at = |s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let mut calendar = MemoryCalendar::default();
        let mut d = day("20260101");
        while d <= day("20270105") {
            let closed = d.weekday().num_days_from_monday() >= 5
                || (day("20260924")..=day("20260928")).contains(&d)
                || d == day("20270101");
            calendar.0.insert(("kr".into(), "krx".into(), d),
                entry("kr", "krx", d, if closed { CalendarState::ConfirmedClosed } else { CalendarState::ConfirmedOpen }));
            d = d.succ_opt().unwrap();
        }
        let e = engine(calendar.clone());
        for (period, date, early, ready) in [
            ("D", "20261023", "2026-10-25T20:10:00+09:00", "2026-10-26T20:10:00+09:00"),
            ("W", "20260921", "2026-09-28T20:10:00+09:00", "2026-09-29T20:10:00+09:00"),
            ("M", "20261001", "2026-11-02T20:09:59+09:00", "2026-11-02T20:10:00+09:00"),
            ("Y", "20260101", "2027-01-03T20:10:00+09:00", "2027-01-04T20:10:00+09:00"),
        ] {
            assert!(confirmation(&e, period, day(date), at(early)).unwrap().is_none(), "{period}");
            assert!(confirmation(&e, period, day(date), at(ready)).unwrap().is_some(), "{period}");
        }
        calendar.0.remove(&("kr".into(), "krx".into(), day("20261024")));
        assert!(confirmation(&engine(calendar), "D", day("20261023"), at("2026-10-26T20:10:00+09:00")).unwrap().is_none());
    }
}
