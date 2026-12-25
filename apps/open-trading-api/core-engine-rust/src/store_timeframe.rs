//! Shared stored-timeframe routing. Adapters supply physical reads, minute
//! labels and grid compatibility; these raw views do not certify completeness.

use crate::{candle::Candle, minute_backing::MinuteLabel};

pub(crate) fn backing_period(
    timeframe: &str,
    grid_exact: impl FnOnce(u32) -> bool,
    direct_present: impl FnOnce(&str) -> bool,
) -> Option<String> {
    if let Some(minutes) = crate::candle_store::minute_ncnt(timeframe) {
        return crate::minute_backing::select_minute_backing(
            minutes, direct_present(&format!("{minutes}m")), grid_exact(minutes),
        );
    }
    crate::candle_store::period_for_timeframe(timeframe).map(str::to_string)
}

/// The backtest contract is independent of the raw store view used by charts.
pub(crate) fn backtest_backing_period(timeframe: &str, allow_1m_fallback: bool) -> Option<String> {
    if let Some(minutes) = crate::candle_store::minute_ncnt(timeframe) {
        return Some(crate::minute_backing::backtest_minute_backing(minutes, allow_1m_fallback));
    }
    crate::candle_store::period_for_timeframe(timeframe).map(str::to_string)
}

pub(crate) fn read_for_timeframe(
    timeframe: &str,
    grid_exact: impl FnOnce(u32) -> bool,
    label: MinuteLabel,
    mut read: impl FnMut(&str) -> Vec<Candle>,
) -> Vec<Candle> {
    if let Some(minutes) = crate::candle_store::minute_ncnt(timeframe) {
        return crate::minute_backing::read_minutes(minutes, grid_exact(minutes), label, read);
    }
    crate::candle_store::period_for_timeframe(timeframe).map(&mut read).unwrap_or_default()
}

/// Shared boolean query parsing for `include_today`.
pub(crate) fn parse_include_today(raw: Option<&str>, default: bool) -> bool {
    match raw
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

/// Provider observation period validation (KR rejects foreign minute periods).
pub(crate) fn valid_period(market: Option<&str>, period: &str) -> bool {
    matches!(period, "D" | "W" | "M" | "Y" | "1m")
        || (market != Some("kr")
            && matches!(period, "3m" | "5m" | "10m" | "15m" | "30m" | "60m" | "120m" | "240m"))
}

/// US store coordinate period validation.
pub(crate) fn valid_us_period(period: &str) -> bool {
    matches!(period, "D" | "W" | "M" | "Y")
        || crate::candle_store::minute_ncnt(period).is_some()
}

/// Canonical benchmark timeframe component (`D`/`W`/`M`/`Y`/`Nm`).
pub(crate) fn canonical_timeframe(raw: &str) -> Option<String> {
    let normalized = crate::historical_reader::normalize_timeframe(raw);
    crate::util::safe_path_component(&normalized).map(str::to_owned)
}

/// Canonical provider observation period to its expectation timeframe.
pub(crate) fn canonical_period_timeframe(
    period: &str,
) -> anyhow::Result<Option<crate::candle_expectations::Timeframe>> {
    if crate::candle_store::minute_ncnt(period).is_some() {
        Ok(None)
    } else {
        crate::candle_expectations::Timeframe::parse(period).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_read_and_backing_share_aliases_and_do_not_fallback() {
        for (timeframe, period) in [("1d", "D"), ("1w", "W"), ("1mo", "M"), ("1y", "Y")] {
            for label in [MinuteLabel::Start, MinuteLabel::End] {
                assert_eq!(backing_period(timeframe, |_| panic!("period grid"), |_| panic!("period probe")), Some(period.into()));
                let expected = vec![Candle::new(86400, 1., 2., 1., 2., 0.)];
                assert_eq!(read_for_timeframe(timeframe, |_| panic!("period grid"), label, |p| {
                    assert_eq!(p, period); expected.clone()
                }), expected);
                assert!(read_for_timeframe(timeframe, |_| true, label, |p| {
                    assert_eq!(p, period); vec![]
                }).is_empty());
            }
        }
        assert!(read_for_timeframe("invalid", |_| true, MinuteLabel::Start, |_| panic!("invalid read")).is_empty());
        assert_eq!(backing_period("invalid", |_| true, |_| panic!("invalid probe")), None);
    }
}
