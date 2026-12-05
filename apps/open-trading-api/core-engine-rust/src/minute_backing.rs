//! Shared minute backing selection. Market adapters supply grid compatibility
//! and timestamp labels; neither an existing file nor a generation proves gaps.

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

/// Backtest minute sources are fixed by market. Domestic inputs always start
/// from 1m, including when a legacy LS native file still exists.
pub(crate) fn backtest_minute_backing(minutes: u32, allow_1m_fallback: bool) -> String {
    if allow_1m_fallback {
        "1m".into()
    } else {
        format!("{minutes}m")
    }
}

/// Store and backtest views share selection and received-row arithmetic.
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
    fn minute_buckets_keep_ohlcv_for_both_label_conventions() {
        for label in [MinuteLabel::Start, MinuteLabel::End] {
            let offset = if label == MinuteLabel::End { 60 } else { 0 };
            let bars: Vec<_> = (0..3).map(|n| Candle::new(86400 + offset + n*60, 10.+n as f64, 14., 9., 11.+n as f64, 2.)).collect();
            let out = aggregate_minutes(&bars, 3, label);
            assert_eq!(out, vec![Candle::new(86400 + if label == MinuteLabel::End {180} else {0}, 10.,14.,9.,13.,6.)]);
        }
    }
    #[test]
    fn w4_sparse_three_minute_values_and_empty_bucket() {
        for label in [MinuteLabel::Start, MinuteLabel::End] {
            let offset = if label == MinuteLabel::End { 60 } else { 0 };
            let start = 86400 + offset;
            let bars = [Candle::new(start,10.,12.,9.,11.,2.), Candle::new(start+120,11.,15.,10.,14.,3.),
                        Candle::new(start+360,77.,79.,70.,78.,0.)];
            let first = if label == MinuteLabel::End { 86580 } else { 86400 };
            assert_eq!(aggregate_minutes(&bars,3,label), vec![Candle::new(first,10.,15.,9.,14.,5.),
                Candle::new(first+360,77.,79.,70.,78.,0.)]);
            assert!(aggregate_minutes(&[],3,label).is_empty());
        }
    }

}
