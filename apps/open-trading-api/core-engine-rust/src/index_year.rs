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

pub(crate) fn closed_years(rows: &[Row], as_of: i64) -> Result<Vec<Candle>, String> {
    let mut years: BTreeMap<i32, BTreeMap<u32, &Row>> = BTreeMap::new();
    for row in rows {
        let date = chrono::DateTime::from_timestamp(row.candle.ts, 0)
            .ok_or("YEAR_SOURCE_UNVERIFIED: invalid monthly timestamp")?;
        if years
            .entry(date.year())
            .or_default()
            .insert(date.month(), row)
            .is_some()
        {
            return Err(format!(
                "YEAR_MONTHS_DUPLICATE: {}-{}",
                date.year(),
                date.month()
            ));
        }
    }
    if years.is_empty() {
        return Err("YEAR_MONTHS_INCOMPLETE: empty monthly input".into());
    }
    if years.keys().zip(years.keys().skip(1)).any(|(a, b)| *b != *a + 1) {
        return Err("YEAR_MONTHS_INCOMPLETE: missing year in monthly coverage".into());
    }
    let mut result = Vec::new();
    for (year, months) in years {
        let closed_at = chrono_tz::America::New_York
            .with_ymd_and_hms(year + 1, 1, 1, 0, 0, 0)
            .single()
            .ok_or("YEAR_SOURCE_UNVERIFIED: invalid year")?
            .timestamp();
        if as_of < closed_at {
            return Err(format!("YEAR_NOT_CLOSED: {year}"));
        }
        if months.len() != 12 {
            return Err(format!(
                "YEAR_MONTHS_INCOMPLETE: {year}: {}/12",
                months.len()
            ));
        }
        let first = months[&1];
        for row in months.values() {
            let c = row.candle;
            if row.source != "ls"
                || row.price_basis.is_empty()
                || row.price_basis == "unknown"
                || row.price_basis != first.price_basis
                || !crate::candle_csv::is_hash(&row.proof_id)
                || [c.open, c.high, c.low, c.close, c.volume]
                    .iter()
                    .any(|x| !x.is_finite())
                || c.low <= 0.0
                || c.high < c.open.max(c.close)
                || c.low > c.open.min(c.close)
                || c.volume < 0.0
            {
                return Err(format!(
                    "YEAR_SOURCE_UNVERIFIED: {year}: monthly source/basis/proof/OHLCV"
                ));
            }
        }
        result.push(Candle::new(
            Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0)
                .single()
                .unwrap()
                .timestamp(),
            first.candle.open,
            months
                .values()
                .map(|r| r.candle.high)
                .fold(f64::NEG_INFINITY, f64::max),
            months
                .values()
                .map(|r| r.candle.low)
                .fold(f64::INFINITY, f64::min),
            months[&12].candle.close,
            months.values().map(|r| r.candle.volume).sum(),
        ));
    }
    Ok(result)
}

/// Coverage is about every requested year label, separately from 12-month validity.
pub(crate) fn require_coverage(
    candles: &[Candle],
    start: chrono::NaiveDate,
    end: chrono::NaiveDate,
) -> Result<(), String> {
    let years: std::collections::BTreeSet<_> = candles.iter()
        .filter_map(|c| chrono::DateTime::from_timestamp(c.ts, 0))
        .map(|date| date.year()).collect();
    if (start.year()..=end.year()).any(|year| !years.contains(&year)) {
        return Err("SERIES_INPUT_UNAVAILABLE: overseas index Y requested coverage".into());
    }
    Ok(())
}

pub(crate) fn read(data_root: &str, target: &str, as_of: i64) -> Result<Vec<Candle>, String> {
    if !matches!(target, "spx" | "comp" | "dji") {
        return Err(format!("SERIES_TARGET_UNSUPPORTED: {target}"));
    }
    crate::historical_reader::HistoricalAuthorityProof::capture(data_root)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {target}: {e}"))?;
    let path = crate::benchmark_store::csv_path(data_root, "us", "1mo", target).unwrap();
    let rows = crate::candle_csv::read(&path)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {target}: {e}"))?;
    let coordinate = crate::candle_wal::coordinate(data_root, &path)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {e}"))?;
    crate::candle_provenance::verify(data_root, &coordinate, &rows)
        .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {target}: {e}"))?;
    let mut proofs = BTreeMap::new();
    for row in &rows {
        if !proofs.contains_key(&row.proof_id) {
            let bytes = std::fs::read(crate::candle_provenance::path(data_root, &row.proof_id))
                .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {e}"))?;
            let proof: crate::candle_provenance::Proof = serde_json::from_slice(&bytes)
                .map_err(|e| format!("YEAR_SOURCE_UNVERIFIED: {e}"))?;
            proofs.insert(row.proof_id.clone(), proof);
        }
        let closed_at = visible_at(row.candle.ts, "1mo");
        if !proofs[&row.proof_id].provider_proofs.iter().any(|p| {
            p.provider == "ls"
                && p.endpoint_tr == "t3518"
                && p.http_status == 200
                && p.rows_quarantined == 0
                && p.partial_resume_cursor.is_empty()
                && p.end_proof.is_some()
                && chrono::DateTime::parse_from_rfc3339(&p.response_at)
                    .is_ok_and(|at| at.timestamp() >= closed_at)
        }) {
            return Err(format!(
                "YEAR_SOURCE_UNVERIFIED: {target}: confirmed monthly coverage proof"
            ));
        }
    }
    closed_years(&rows, as_of)
}
