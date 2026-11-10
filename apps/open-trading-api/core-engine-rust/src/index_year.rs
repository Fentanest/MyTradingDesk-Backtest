//! U35 consumption only. Never writes a Y candle. Python copy: lean_backend/index_year.py.
use std::collections::BTreeMap;

use chrono::{Datelike, TimeZone, Utc};

use crate::{candle::Candle, candle_csv::Row};

/// Conservative closed-period boundary in the index market; no trading-day guess.
pub(crate) fn visible_at(ts: i64, timeframe: &str) -> i64 {
    let date = chrono::DateTime::from_timestamp(ts, 0)
        .unwrap()
        .date_naive();
    let next = match timeframe {
        "1y" => chrono::NaiveDate::from_ymd_opt(date.year() + 1, 1, 1).unwrap(),
        "1mo" => chrono::NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
            .unwrap()
            .checked_add_months(chrono::Months::new(1))
            .unwrap(),
        "1w" => date + chrono::Duration::days(7 - i64::from(date.weekday().num_days_from_monday())),
        _ => return ts,
    };
    chrono_tz::America::New_York
        .from_local_datetime(&next.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .unwrap()
        .timestamp()
}

/// Y bars from received monthly rows. Only calculation meaning is checked
/// (duplicate month keys, invalid prices); no calendar, closure, 12-month or
/// proof condition. A year's availability clock is the shared C1 clock.
pub(crate) fn years_from_months(rows: &[Row]) -> Result<Vec<Candle>, String> {
    let mut years: BTreeMap<i32, BTreeMap<u32, &Row>> = BTreeMap::new();
    for row in rows {
        let date = chrono::DateTime::from_timestamp(row.candle.ts, 0)
            .ok_or("YEAR_PRICE_INVALID: invalid monthly timestamp")?;
        let c = row.candle;
        if [c.open, c.high, c.low, c.close, c.volume].iter().any(|x| !x.is_finite())
            || c.low <= 0.0
            || c.high < c.open.max(c.close)
            || c.low > c.open.min(c.close)
            || c.volume < 0.0
        {
            return Err(format!("YEAR_PRICE_INVALID: {}-{}: monthly OHLCV", date.year(), date.month()));
        }
        if years.entry(date.year()).or_default().insert(date.month(), row).is_some() {
            return Err(format!("YEAR_MONTHS_DUPLICATE: {}-{}", date.year(), date.month()));
        }
    }
    Ok(years
        .into_iter()
        .map(|(year, months)| {
            let (first, last) = (months.values().next().unwrap(), months.values().next_back().unwrap());
            Candle::new(
                Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single().unwrap().timestamp(),
                first.candle.open,
                months.values().map(|r| r.candle.high).fold(f64::NEG_INFINITY, f64::max),
                months.values().map(|r| r.candle.low).fold(f64::INFINITY, f64::min),
                last.candle.close,
                months.values().map(|r| r.candle.volume).sum(),
            )
        })
        .collect())
}

pub(crate) fn read(data_root: &str, target: &str) -> Result<Vec<Candle>, String> {
    if !matches!(target, "spx" | "comp" | "dji") {
        return Err(format!("SERIES_TARGET_UNSUPPORTED: {target}"));
    }
    let path = crate::benchmark_store::csv_path(data_root, "us", "1mo", target).unwrap();
    let rows = crate::candle_csv::read(&path)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {target}: {e}"))?;
    years_from_months(&rows)
}
