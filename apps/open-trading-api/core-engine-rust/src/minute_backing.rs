//! Shared minute backing selection. Market adapters supply grid compatibility
//! and timestamp labels; neither an existing file nor a generation proves gaps.

use std::collections::{BTreeMap, BTreeSet};
use crate::candle::Candle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MinuteLabel { Start, End }

impl MinuteLabel {
    pub(crate) fn bucket(self, ts: i64, minutes: u32) -> i64 {
        let width = i64::from(minutes) * 60;
        match self {
            Self::Start => ts.div_euclid(width) * width,
            Self::End => (ts - 1).div_euclid(width) * width + width,
        }
    }
}

/// Prefer native rows even when fallback would be incompatible (US 120/240m).
/// Availability is supplied by the adapter: do not probe another market's path.
pub(crate) fn select_minute_backing(minutes: u32, direct: bool, grid_exact: bool) -> Option<String> {
    if minutes == 0 { return None; }
    if direct || minutes == 1 { Some(format!("{minutes}m")) }
    else if grid_exact { Some("1m".into()) }
    else { None }
}

/// Legacy raw-store views share selection and arithmetic. These views alone
/// are not admissibility proof for backtests; the proven loader checks slots.
pub(crate) fn read_minutes(
    minutes: u32, grid_exact: bool, label: MinuteLabel,
    mut read: impl FnMut(&str) -> Vec<Candle>,
) -> Vec<Candle> {
    let direct = read(&format!("{minutes}m"));
    match select_minute_backing(minutes, !direct.is_empty(), grid_exact).as_deref() {
        Some("1m") if minutes > 1 => aggregate_minutes(&read("1m"), minutes, label),
        Some(_) => direct,
        None => vec![],
    }
}

pub(crate) fn aggregate_minutes(bars: &[Candle], minutes: u32, label: MinuteLabel) -> Vec<Candle> {
    if minutes <= 1 { return bars.to_vec(); }
    let mut out: Vec<Candle> = Vec::new();
    for c in bars {
        let bucket = label.bucket(c.ts, minutes);
        match out.last_mut() {
            Some(b) if b.ts == bucket => {
                b.high = b.high.max(c.high); b.low = b.low.min(c.low);
                b.close = c.close; b.volume += c.volume;
            }
            _ => out.push(Candle { ts: bucket, ..*c }),
        }
    }
    out
}

/// Calendar-generated 1m labels are the source completeness proof. Check every
/// populated bucket against them, including partial session/print boundaries.
/// A wholly absent bucket remains absent; never fill or certify it as no-trade.
pub(crate) fn aggregate_proven_minutes(
    bars: &[Candle], minutes: u32, label: MinuteLabel, expected: &BTreeSet<i64>,
) -> Result<Vec<Candle>, String> {
    if minutes == 0 { return Err("historical_data_unavailable: invalid minute width".into()); }
    let mut actual = BTreeMap::<i64, BTreeSet<i64>>::new();
    let mut previous = None;
    for bar in bars {
        if previous.is_some_and(|ts| ts >= bar.ts) || !expected.contains(&bar.ts) {
            return Err(format!("historical_data_unavailable: unproved minute label {}", bar.ts));
        }
        previous = Some(bar.ts);
        actual.entry(label.bucket(bar.ts, minutes)).or_default().insert(bar.ts);
    }
    let mut required = BTreeMap::<i64, BTreeSet<i64>>::new();
    for ts in expected {
        let bucket = label.bucket(*ts, minutes);
        if actual.contains_key(&bucket) { required.entry(bucket).or_default().insert(*ts); }
    }
    for (bucket, labels) in actual {
        if required.get(&bucket) != Some(&labels) {
            return Err(format!("historical_data_unavailable: incomplete 1m backing for {minutes}m bucket {bucket}"));
        }
    }
    Ok(aggregate_minutes(bars, minutes, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_priority_and_market_grid_policy() {
        for minutes in [1, 3, 60, 120, 240] {
            for grid in [true, false] {
                assert_eq!(select_minute_backing(minutes, true, grid), Some(format!("{minutes}m")));
            }
            assert_eq!(select_minute_backing(minutes, false, true), Some("1m".into()));
            assert_eq!(select_minute_backing(minutes, false, 60 % minutes == 0),
                (60 % minutes == 0).then(|| "1m".into()));
        }
    }

    #[test]
    fn complete_labels_preserve_ohlcv_and_gaps_are_not_aggregated() {
        for label in [MinuteLabel::Start, MinuteLabel::End] {
            let offset = if label == MinuteLabel::End { 60 } else { 0 };
            let bars: Vec<_> = (0..3).map(|n| Candle::new(86400 + offset + n*60, 10.+n as f64, 14., 9., 11.+n as f64, 2.)).collect();
            let expected = bars.iter().map(|c| c.ts).collect();
            let out = aggregate_proven_minutes(&bars, 3, label, &expected).unwrap();
            assert_eq!(out, vec![Candle::new(86400 + if label == MinuteLabel::End {180} else {0}, 10.,14.,9.,13.,6.)]);
            let gap = vec![bars[0], bars[2]];
            assert!(aggregate_proven_minutes(&gap, 3, label, &expected).unwrap_err().contains("incomplete 1m"));
            assert!(aggregate_proven_minutes(&bars, 3, label, &BTreeSet::new()).unwrap_err().contains("unproved minute"));
            assert!(aggregate_proven_minutes(&[bars[0],bars[0]], 3, label, &expected).is_err());
        }
    }
}
