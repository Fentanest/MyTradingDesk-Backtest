//! Shared market-session helpers for intraday indicator definitions (BT #108 /
//! WTS #134). Minute `obv`, `*_divergence` and `higher_tf_*` use a finite,
//! reproducible reference point: the first bar of the market-local trading
//! day, or a fixed-length window. The trading-day key is the single source of
//! that boundary; L2 `#76`/`#77` reuse it.
use chrono::{Datelike, TimeZone, Utc};

/// Market whose local calendar decides the trading-day boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarketTimezone {
    /// `Asia/Seoul` calendar date.
    Kr,
    /// `America/New_York` trading date (20:00 ET daytime rolls to the next date).
    Us,
}

impl MarketTimezone {
    /// Maps the interpreter's `__n2_session_timezone` state value.
    pub(crate) fn from_zone_name(name: &str) -> Option<Self> {
        match name {
            "Asia/Seoul" => Some(Self::Kr),
            crate::us_session::ZONE_NAME => Some(Self::Us),
            _ => None,
        }
    }
}

/// `(year, ordinal)` of the market-local trading day containing `ts` (epoch s).
pub(crate) fn session_day_key(ts: i64, tz: MarketTimezone) -> Option<(i32, u32)> {
    match tz {
        MarketTimezone::Kr => {
            let local = chrono_tz::Asia::Seoul.from_utc_datetime(&Utc.timestamp_opt(ts, 0).single()?.naive_utc());
            Some((local.year(), local.ordinal()))
        }
        MarketTimezone::Us => {
            use chrono::Timelike;
            let local = crate::us_session::local_naive_from_epoch(ts);
            let mut date = local.date();
            if local.hour() >= 20 {
                date = date.succ_opt()?;
            }
            Some((date.year(), date.ordinal()))
        }
    }
}

/// Market the evaluated candles belong to (set once per run, not per series).
/// The selected order session is deliberately not part of it: it only scopes
/// orders, never the indicator input line (approved #134 contract C1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalMarket {
    pub(crate) tz: MarketTimezone,
}

impl EvalMarket {
    pub(crate) fn new(is_us: bool) -> Self {
        Self { tz: if is_us { MarketTimezone::Us } else { MarketTimezone::Kr } }
    }

    #[allow(dead_code)]
    pub(crate) fn is_us(&self) -> bool {
        self.tz == MarketTimezone::Us
    }
}

/// Per-series evaluation context. `is_intraday` is decided by the evaluated
/// series' own `series_ref.timeframe` (a daily `obv@1d` inside a 5m strategy
/// keeps the daily definition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndicatorEvalContext {
    pub(crate) market_tz: MarketTimezone,
    pub is_intraday: bool,
    /// First index a caller will read (the evaluation cursor minus the largest
    /// look-back offset). Minute divergence leaves earlier bars NaN, which turns
    /// a per-bar prefix replay from O(N^2 W) into O(offset W). `0` = every bar.
    pub(crate) eval_from: usize,
}

impl IndicatorEvalContext {
    pub(crate) fn new(market_tz: MarketTimezone, timeframe: &str) -> Self {
        Self { market_tz, is_intraday: is_intraday_timeframe(timeframe), eval_from: 0 }
    }
}

/// Minute timeframes (`1m`, `5m`, `60m`, `1h`) are intraday; `1d` and above are not.
pub(crate) fn is_intraday_timeframe(timeframe: &str) -> bool {
    let tf = timeframe.trim().to_ascii_lowercase();
    if tf.ends_with("mo") {
        return false;
    }
    (tf.ends_with('m') || tf.ends_with('h')) && tf[..tf.len() - 1].parse::<u32>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kr_key_uses_seoul_calendar_date() {
        // 2026-03-02 00:30 KST = 2026-03-01 15:30 UTC
        let ts = Utc.with_ymd_and_hms(2026, 3, 1, 15, 30, 0).unwrap().timestamp();
        assert_eq!(session_day_key(ts, MarketTimezone::Kr), Some((2026, 61)));
        assert_eq!(session_day_key(ts - 1800, MarketTimezone::Kr), Some((2026, 61))); // 00:00 KST
        assert_eq!(session_day_key(ts - 1801, MarketTimezone::Kr), Some((2026, 60))); // 23:59:59 KST
    }

    #[test]
    fn us_key_rolls_daytime_to_next_trading_date_across_dst() {
        // Sat 2026-03-07 20:00 EST -> next date (Sunday ordinal 66); 2026-03-08 is the DST day.
        let est = chrono_tz::America::New_York
            .with_ymd_and_hms(2026, 3, 6, 19, 59, 0).unwrap().timestamp();
        let next = chrono_tz::America::New_York
            .with_ymd_and_hms(2026, 3, 6, 20, 0, 0).unwrap().timestamp();
        assert_eq!(session_day_key(est, MarketTimezone::Us), Some((2026, 65)));
        assert_eq!(session_day_key(next, MarketTimezone::Us), Some((2026, 66)));
        let after_dst = chrono_tz::America::New_York
            .with_ymd_and_hms(2026, 3, 9, 4, 0, 0).unwrap().timestamp();
        assert_eq!(session_day_key(after_dst, MarketTimezone::Us), Some((2026, 68)));
    }

    #[test]
    fn intraday_follows_timeframe_text() {
        for tf in ["1m", "5m", "15m", "60m", "1h"] {
            assert!(is_intraday_timeframe(tf), "{tf}");
        }
        for tf in ["1d", "1w", "1mo", "1y", ""] {
            assert!(!is_intraday_timeframe(tf), "{tf}");
        }
    }
}
