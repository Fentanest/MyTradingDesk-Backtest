//! Shared fixtures for the overseas-chart tests.

use crate::ls_rest::{parse_g3203_candles, OverseasCandle};
use crate::us_minute_core::relabel_minute_bars_to_interval_start;

pub(crate) fn bar(date: &str, time: &str) -> OverseasCandle {
    let state = crate::us_session::from_local(date, time);
    OverseasCandle {
        ts: crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date, time),
        local_date: date.to_string(),
        local_time: time.to_string(),
        trading_date: state
            .as_ref()
            .map(|s| s.trading_date.clone())
            .unwrap_or_default(),
        session: state.as_ref().map(|s| s.code),
        open: 1.0,
        high: 2.0,
        low: 0.5,
        close: 1.5,
        volume: 10.0,
        amount: 15.0,
    }
}

pub(crate) fn raw_bars(fixture: &str) -> Vec<OverseasCandle> {
    let payload: serde_json::Value = serde_json::from_str(fixture).expect("fixture JSON");
    let bars = parse_g3203_candles(&payload);
    assert!(!bars.is_empty(), "fixture is empty");
    bars
}

pub(crate) fn relabeled(fixture: &str, ncnt: u32) -> Vec<OverseasCandle> {
    let mut bars = raw_bars(fixture);
    relabel_minute_bars_to_interval_start(&mut bars, ncnt);
    bars
}

pub(crate) fn find(bars: &[OverseasCandle], date: &str, time: &str) -> OverseasCandle {
    bars.iter()
        .find(|c| c.local_date == date && c.local_time == time)
        .unwrap_or_else(|| panic!("missing bar {date} {time}"))
        .clone()
}

pub(crate) fn first_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
    bars.iter()
        .find(|c| c.session == Some(code))
        .unwrap_or_else(|| panic!("missing session {code}"))
        .clone()
}

pub(crate) fn last_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
    bars.iter()
        .rfind(|c| c.session == Some(code))
        .unwrap_or_else(|| panic!("missing session {code}"))
        .clone()
}
