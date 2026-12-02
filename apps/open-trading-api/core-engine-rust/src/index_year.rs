//! U35 consumption only. Never writes a Y candle. Python copy: lean_backend/index_year.py.
use std::collections::BTreeMap;

use chrono::{Datelike, TimeZone, Utc};

use crate::{candle::Candle, candle_csv::Row};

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
    let path = crate::benchmark_store::csv_path(data_root, "us", "1mo", target)
        .ok_or_else(|| format!("SERIES_TARGET_UNSUPPORTED: {target}"))?;
    let rows = crate::candle_csv::read(&path)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {target}: {e}"))?;
    years_from_months(&rows)
}

#[cfg(test)]
mod w3c_tests {
    use super::*;
    #[test]
    fn w3c_open_year_reader_and_existing_physical_alias_keep_received_values() {
        let root_dir = crate::test_temp::TestTempDir::new("w3c-year");
        let root = root_dir.to_path_buf();
        let path=crate::benchmark_store::csv_path(root.to_str().unwrap(),"us","1mo","SPI@SPX").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let row=Candle::new(Utc.with_ymd_and_hms(2026,1,1,0,0,0).unwrap().timestamp(),100.,125.,99.,120.,7.);
        let original=crate::candle_csv::Row::legacy(row).encode();
        std::fs::write(&path,&original).unwrap();
        assert_eq!(read(root.to_str().unwrap(),"spx").unwrap(),vec![row]);
        assert_eq!(read(root.to_str().unwrap(),"SPI@SPX").unwrap(),vec![row]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(),original);
        assert!(!root.join("candle-store/index/us/Y").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
