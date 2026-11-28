//! U28-A: domestic W/M/Y logical dates and existing N2 calendar evidence.
//! A holiday label is not an open day. Verify the complete containing bucket,
//! with NXT cutover and unified component evidence, before claiming completion.
use super::*;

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
