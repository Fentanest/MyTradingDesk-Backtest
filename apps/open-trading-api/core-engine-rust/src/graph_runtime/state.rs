use std::collections::BTreeMap;

use serde_json::Value;

use crate::strategy_runtime_types::Side;
use crate::strategy_runtime_types::WatchBotStockRuntime;

/// 현재 보유 수량. `equity_pct` 손절이 "손실 **금액**" 을 재려면 필요하다.
pub const STATE_POSITION_QTY: &str = "position_qty";
/// 계좌 총자산(현금 + 평가금액). `equity_pct` 손절의 분모다.
/// 백테스터는 매 봉 채우고, 실매매는 계좌 스냅샷이 있을 때만 채운다 —
/// 없으면 그 손절은 발동하지 않는다(모르면서 자르는 쪽이 더 나쁘다).
pub const STATE_ACCOUNT_EQUITY: &str = "account_equity";
pub const STATE_HIGHEST_SINCE_ENTRY: &str = "highest_since_entry";
pub const STATE_LOWEST_SINCE_ENTRY: &str = "lowest_since_entry";
pub const STATE_LAST_EXIT_PRICE: &str = "last_exit_price";
pub const STATE_ENTRY_PRICE: &str = "entry_price";
/// First fill price that opened the current trade *episode*. Unlike `entry_price`
/// (which is the volume-weighted average and moves on every scale-in), this is
/// stamped once on a fresh entry and left untouched through pyramiding and partial
/// exits, so a take-profit "진입가격 기준" anchor measures from the original entry.
/// Cleared only when the position fully closes.
pub const STATE_FIRST_ENTRY_PRICE: &str = "first_entry_price";
/// Share count of the first fill that opened the episode. Used as the base that
/// `scale_in` / `scale_out` fractions are measured against (e.g. `scale_out 0.3`
/// sells 30% of this), so partial toggles are symmetric regardless of how the
/// holding has drifted. Stamped on fresh entry, cleared on full close.
pub const STATE_FIRST_ENTRY_QTY: &str = "first_entry_qty";
/// Number of times a fresh position has been opened in the current symbol session.
/// First entry is `0`, each re-entry after a full exit increments it. Unlike the
/// per-episode anchors this is per-symbol and is NOT cleared on a flat close, so a
/// strategy can tell "first exit (re-buyable)" from "final exit" via re-entry count.
pub const STATE_REENTRY_COUNT: &str = "reentry_count";
pub const STATE_POSITION_STATE: &str = "position_state";
/// Unix-seconds timestamp of the bar on which the current position was first
/// opened. Set by the interpreter when a fresh entry fires (see
/// `graph_runtime::interpreter`), and cleared here whenever the row goes flat so a
/// later `time_stop` risk node measures holding time from the *new* entry only.
pub const STATE_ENTRY_TIME: &str = "entry_time";
/// Wilder ATR (stop-loss period) of the completed entry bar. Stamped on a fresh
/// entry and cleared on a full exit, so an ATR stop stays fixed at the entry value.
pub const STATE_ENTRY_ATR: &str = "entry_atr";
/// Same for the `take_profit` ATR period (which may differ from the stop-loss one).
pub const STATE_ENTRY_TP_ATR: &str = "entry_tp_atr";
/// Unix seconds of the bar on which the last full exit happened. Kept while flat.
pub const STATE_LAST_EXIT_TIME: &str = "last_exit_time";
/// Like `last_exit_time` but only set when that full exit was a loss; a profit or
/// break-even full exit resets it to `Null` so an old loss cannot block re-entry.
pub const STATE_LAST_LOSS_EXIT_TIME: &str = "last_loss_exit_time";
/// Scale-ins since the fresh entry (`0` on entry, `+1` per add, `0` on full exit).
pub const STATE_SCALE_IN_COUNT: &str = "scale_in_count";

/// Last Wilder ATR value of `candles` for `period`; `None` while warming up or when
/// the value is not finite and positive (never a 0/NaN fallback).
pub fn latest_atr(candles: &[crate::candle::Candle], period: usize) -> Option<f64> {
    atr_series(candles, period).last().copied().flatten()
}

/// Wilder ATR per bar (`None` during warm-up or for non-finite / `<= 0` values).
pub fn atr_series(candles: &[crate::candle::Candle], period: usize) -> Vec<Option<f64>> {
    if period == 0 || candles.len() < period {
        return vec![None; candles.len()];
    }
    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    crate::indicators::atr(&high, &low, &close, period)
        .into_iter()
        .map(|v| Some(v).filter(|v| v.is_finite() && *v > 0.0))
        .collect()
}

/// Record a full exit for `reentry_cooldown`. Must run after the post-fill state
/// patch is applied so the real fill (not the signal-time guess) is authoritative.
pub fn record_exit_timestamp(row: &mut WatchBotStockRuntime, exit_ts: i64, is_loss: bool) {
    let state = ensure_state_map(row);
    state.insert(STATE_LAST_EXIT_TIME.to_string(), Value::from(exit_ts));
    state.insert(
        STATE_LAST_LOSS_EXIT_TIME.to_string(),
        if is_loss { Value::from(exit_ts) } else { Value::Null },
    );
}

/// Whether a full sell at `fill_price` closes the position at a loss. Call before
/// the row's average entry price is cleared.
pub fn full_exit_is_loss(row: &WatchBotStockRuntime, fill_price: f64) -> bool {
    row.strategy_avg_entry_price
        .filter(|v| v.is_finite())
        .or_else(|| row.graph_state.get(STATE_ENTRY_PRICE).and_then(Value::as_f64))
        .is_some_and(|avg| fill_price < avg)
}

/// A full-exit post-fill patch must not be applied when the sell only partly filled.
pub fn strip_full_exit_updates(post_fill: &mut BTreeMap<String, Value>) {
    for key in [
        STATE_ENTRY_TIME,
        STATE_ENTRY_ATR,
        STATE_ENTRY_TP_ATR,
        STATE_LAST_EXIT_TIME,
        STATE_LAST_LOSS_EXIT_TIME,
    ] {
        post_fill.remove(key);
    }
}

fn ensure_state_map(row: &mut WatchBotStockRuntime) -> &mut BTreeMap<String, Value> {
    &mut row.graph_state
}

pub fn seed_graph_state_defaults(
    row: &mut WatchBotStockRuntime,
    defaults: &BTreeMap<String, Value>,
) {
    let state = ensure_state_map(row);
    for (key, value) in defaults {
        state.entry(key.clone()).or_insert_with(|| value.clone());
    }
}

pub fn apply_graph_state_updates(
    row: &mut WatchBotStockRuntime,
    updates: &BTreeMap<String, Value>,
) {
    let state = ensure_state_map(row);
    for (key, value) in updates {
        state.insert(key.clone(), value.clone());
    }
}

fn write_optional_number(state: &mut BTreeMap<String, Value>, key: &str, value: Option<f64>) {
    match value.filter(|raw| raw.is_finite()) {
        Some(number) => {
            state.insert(key.to_string(), Value::from(number));
        }
        None => {
            state.insert(key.to_string(), Value::Null);
        }
    }
}

fn write_string(state: &mut BTreeMap<String, Value>, key: &str, value: &str) {
    state.insert(key.to_string(), Value::String(value.to_string()));
}

fn current_string<'a>(state: &'a BTreeMap<String, Value>, key: &str) -> Option<&'a str> {
    state.get(key).and_then(Value::as_str)
}

fn should_replace_builtin_position_state(current: Option<&str>) -> bool {
    current.is_none()
        || matches!(
            current,
            Some("flat") | Some("in_position") | Some("holding")
        )
}

fn sync_builtin_position_state(state: &mut BTreeMap<String, Value>, next: &str) {
    let current = current_string(state, STATE_POSITION_STATE);
    if should_replace_builtin_position_state(current) {
        write_string(state, STATE_POSITION_STATE, next);
    }
}

/// 계좌 총자산을 상태에 적는다. `equity_pct` 손절이 이걸 분모로 쓴다.
pub fn sync_account_equity(row: &mut WatchBotStockRuntime, equity: Option<f64>) {
    let state = ensure_state_map(row);
    write_optional_number(
        state,
        STATE_ACCOUNT_EQUITY,
        equity.filter(|value| value.is_finite() && *value > 0.0),
    );
}

pub fn sync_builtin_state_from_price(row: &mut WatchBotStockRuntime, latest_price: Option<f64>) {
    let strategy_qty = row.strategy_qty.unwrap_or_default();
    let strategy_peak_price = row.strategy_peak_price.filter(|value| value.is_finite());
    let strategy_trough_price = row.strategy_trough_price.filter(|value| value.is_finite());
    let avg_entry = row
        .strategy_avg_entry_price
        .filter(|value| value.is_finite());
    let state = ensure_state_map(row);

    write_optional_number(state, STATE_POSITION_QTY, Some(strategy_qty as f64));
    if strategy_qty > 0 {
        write_optional_number(
            state,
            STATE_HIGHEST_SINCE_ENTRY,
            strategy_peak_price.or(latest_price),
        );
        write_optional_number(
            state,
            STATE_LOWEST_SINCE_ENTRY,
            strategy_trough_price.or(latest_price),
        );
        if let Some(avg_entry) = avg_entry {
            write_optional_number(state, STATE_ENTRY_PRICE, Some(avg_entry));
        }
        sync_builtin_position_state(state, "in_position");
    } else {
        write_optional_number(state, STATE_HIGHEST_SINCE_ENTRY, None);
        write_optional_number(state, STATE_LOWEST_SINCE_ENTRY, None);
        write_optional_number(state, STATE_ENTRY_PRICE, None);
        write_optional_number(state, STATE_FIRST_ENTRY_PRICE, None);
        write_optional_number(state, STATE_FIRST_ENTRY_QTY, None);
        state.insert(STATE_ENTRY_TIME.to_string(), Value::Null);
        state.insert(STATE_ENTRY_ATR.to_string(), Value::Null);
        state.insert(STATE_ENTRY_TP_ATR.to_string(), Value::Null);
        state.insert(STATE_SCALE_IN_COUNT.to_string(), Value::from(0));
        sync_builtin_position_state(state, "flat");
    }
}

pub fn sync_builtin_state_from_fill(
    row: &mut WatchBotStockRuntime,
    side: Side,
    previous_qty: u64,
    fill_price: f64,
) {
    let strategy_qty = row.strategy_qty.unwrap_or_default();
    let peak = row.strategy_peak_price.filter(|value| value.is_finite());
    let trough = row.strategy_trough_price.filter(|value| value.is_finite());
    let avg_entry = row
        .strategy_avg_entry_price
        .filter(|value| value.is_finite());
    let existing_last_exit = row
        .graph_state
        .get(STATE_LAST_EXIT_PRICE)
        .and_then(Value::as_f64);
    let existing_reentry = row
        .graph_state
        .get(STATE_REENTRY_COUNT)
        .and_then(Value::as_f64);
    let state = ensure_state_map(row);

    match side {
        Side::Buy => {
            if previous_qty == 0 {
                write_optional_number(state, STATE_LAST_EXIT_PRICE, existing_last_exit);
                // Fresh entry opens a new episode: stamp the original entry price and
                // quantity. Both are left untouched on later scale-ins (previous_qty > 0).
                write_optional_number(state, STATE_FIRST_ENTRY_PRICE, Some(fill_price));
                write_optional_number(state, STATE_FIRST_ENTRY_QTY, Some(strategy_qty as f64));
                // Per-symbol re-entry counter: first entry = 0, then +1 each re-entry.
                let next_reentry = existing_reentry.map(|value| value + 1.0).unwrap_or(0.0);
                write_optional_number(state, STATE_REENTRY_COUNT, Some(next_reentry));
                state.insert(STATE_SCALE_IN_COUNT.to_string(), Value::from(0));
            } else {
                let count = state.get(STATE_SCALE_IN_COUNT).and_then(Value::as_f64).unwrap_or(0.0);
                state.insert(STATE_SCALE_IN_COUNT.to_string(), Value::from(count as u64 + 1));
            }
            write_optional_number(state, STATE_ENTRY_PRICE, avg_entry.or(Some(fill_price)));
            write_optional_number(state, STATE_HIGHEST_SINCE_ENTRY, peak.or(Some(fill_price)));
            write_optional_number(state, STATE_LOWEST_SINCE_ENTRY, trough.or(Some(fill_price)));
            sync_builtin_position_state(state, "in_position");
        }
        Side::Sell => {
            if strategy_qty == 0 {
                write_optional_number(state, STATE_LAST_EXIT_PRICE, Some(fill_price));
                write_optional_number(state, STATE_HIGHEST_SINCE_ENTRY, None);
                write_optional_number(state, STATE_LOWEST_SINCE_ENTRY, None);
                write_optional_number(state, STATE_ENTRY_PRICE, None);
                write_optional_number(state, STATE_FIRST_ENTRY_PRICE, None);
                write_optional_number(state, STATE_FIRST_ENTRY_QTY, None);
                state.insert(STATE_ENTRY_TIME.to_string(), Value::Null);
                state.insert(STATE_ENTRY_ATR.to_string(), Value::Null);
                state.insert(STATE_ENTRY_TP_ATR.to_string(), Value::Null);
                state.insert(STATE_SCALE_IN_COUNT.to_string(), Value::from(0));
                sync_builtin_position_state(state, "flat");
            } else {
                write_optional_number(state, STATE_HIGHEST_SINCE_ENTRY, peak);
                write_optional_number(state, STATE_LOWEST_SINCE_ENTRY, trough);
                write_optional_number(state, STATE_ENTRY_PRICE, avg_entry);
                sync_builtin_position_state(state, "in_position");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s2_scale_in_count_and_exit_stamps_follow_the_position_lifecycle() {
        let mut row = WatchBotStockRuntime::default();
        row.strategy_qty = Some(10);
        row.strategy_avg_entry_price = Some(100.0);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 0, 100.0);
        assert_eq!(row.graph_state.get(STATE_SCALE_IN_COUNT), Some(&Value::from(0)));
        row.strategy_qty = Some(15);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 10, 100.0);
        assert_eq!(row.graph_state.get(STATE_SCALE_IN_COUNT), Some(&Value::from(1)));
        // Partial exit keeps the count; a full exit resets it and the entry ATR stamps.
        row.graph_state.insert(STATE_ENTRY_ATR.into(), Value::from(2.0));
        row.strategy_qty = Some(5);
        sync_builtin_state_from_fill(&mut row, Side::Sell, 15, 101.0);
        assert_eq!(row.graph_state.get(STATE_SCALE_IN_COUNT), Some(&Value::from(1)));
        assert_eq!(row.graph_state.get(STATE_ENTRY_ATR), Some(&Value::from(2.0)));
        assert!(full_exit_is_loss(&row, 99.0));
        assert!(!full_exit_is_loss(&row, 100.0));
        row.strategy_qty = Some(0);
        sync_builtin_state_from_fill(&mut row, Side::Sell, 5, 99.0);
        assert_eq!(row.graph_state.get(STATE_SCALE_IN_COUNT), Some(&Value::from(0)));
        assert_eq!(row.graph_state.get(STATE_ENTRY_ATR), Some(&Value::Null));
        // A loss exit sets both stamps; a later profit exit nulls the loss stamp only.
        record_exit_timestamp(&mut row, 100, true);
        assert_eq!(row.graph_state.get(STATE_LAST_LOSS_EXIT_TIME), Some(&Value::from(100)));
        record_exit_timestamp(&mut row, 200, false);
        assert_eq!(row.graph_state.get(STATE_LAST_EXIT_TIME), Some(&Value::from(200)));
        assert_eq!(row.graph_state.get(STATE_LAST_LOSS_EXIT_TIME), Some(&Value::Null));
        // The flat price sync never erases the exit stamps (cooldown outlives the position).
        sync_builtin_state_from_price(&mut row, None);
        assert_eq!(row.graph_state.get(STATE_LAST_EXIT_TIME), Some(&Value::from(200)));
    }

    #[test]
    fn first_entry_price_is_stamped_once_and_survives_scale_in_and_partial_exit() {
        let mut row = WatchBotStockRuntime::default();

        // Fresh entry at 100 -> first_entry stamped, avg = 100.
        row.strategy_qty = Some(10);
        row.strategy_avg_entry_price = Some(100.0);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 0, 100.0);
        assert_eq!(
            row.graph_state.get(STATE_FIRST_ENTRY_PRICE),
            Some(&Value::from(100.0))
        );
        assert_eq!(
            row.graph_state.get(STATE_ENTRY_PRICE),
            Some(&Value::from(100.0))
        );

        // Scale in at 120 -> avg moves to 110, first_entry unchanged.
        row.strategy_qty = Some(20);
        row.strategy_avg_entry_price = Some(110.0);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 10, 120.0);
        assert_eq!(
            row.graph_state.get(STATE_FIRST_ENTRY_PRICE),
            Some(&Value::from(100.0))
        );
        assert_eq!(
            row.graph_state.get(STATE_ENTRY_PRICE),
            Some(&Value::from(110.0))
        );

        // Partial exit (still holding) -> first_entry still unchanged.
        row.strategy_qty = Some(10);
        sync_builtin_state_from_fill(&mut row, Side::Sell, 20, 130.0);
        assert_eq!(
            row.graph_state.get(STATE_FIRST_ENTRY_PRICE),
            Some(&Value::from(100.0))
        );

        // Full exit -> first_entry cleared for the next episode.
        row.strategy_qty = Some(0);
        sync_builtin_state_from_fill(&mut row, Side::Sell, 10, 140.0);
        assert_eq!(
            row.graph_state.get(STATE_FIRST_ENTRY_PRICE),
            Some(&Value::Null)
        );
    }

    #[test]
    fn reentry_count_increments_per_fresh_entry_and_survives_flat() {
        let mut row = WatchBotStockRuntime::default();

        // First entry -> 0.
        row.strategy_qty = Some(10);
        row.strategy_avg_entry_price = Some(100.0);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 0, 100.0);
        assert_eq!(
            row.graph_state.get(STATE_REENTRY_COUNT),
            Some(&Value::from(0.0))
        );

        // Scale-in does not change it.
        row.strategy_qty = Some(20);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 10, 110.0);
        assert_eq!(
            row.graph_state.get(STATE_REENTRY_COUNT),
            Some(&Value::from(0.0))
        );

        // Full exit keeps the counter (per-symbol, survives flat).
        row.strategy_qty = Some(0);
        sync_builtin_state_from_fill(&mut row, Side::Sell, 20, 120.0);
        assert_eq!(
            row.graph_state.get(STATE_REENTRY_COUNT),
            Some(&Value::from(0.0))
        );

        // Re-entry -> 1.
        row.strategy_qty = Some(10);
        row.strategy_avg_entry_price = Some(115.0);
        sync_builtin_state_from_fill(&mut row, Side::Buy, 0, 115.0);
        assert_eq!(
            row.graph_state.get(STATE_REENTRY_COUNT),
            Some(&Value::from(1.0))
        );
    }

#[test]
fn graph_state_preserves_custom_position_state_during_price_sync() {
    let mut row = WatchBotStockRuntime {
        code: "005930".to_string(),
        name: "삼성전자".to_string(),
        strategy_qty: Some(0),
        graph_state: BTreeMap::from([(
            "position_state".to_string(),
            serde_json::Value::String("waiting_rebound".to_string()),
        )]),
        ..WatchBotStockRuntime::default()
    };

    sync_builtin_state_from_price(&mut row, Some(11.0));

    assert_eq!(
        row.graph_state
            .get("position_state")
            .and_then(|value| value.as_str()),
        Some("waiting_rebound")
    );
}

#[test]
fn price_sync_extrema() {
    let mut row = WatchBotStockRuntime { strategy_qty: Some(5), strategy_peak_price: Some(13.0), strategy_trough_price: Some(13.0), ..Default::default() };
    sync_builtin_state_from_price(&mut row, Some(13.0));
    assert_eq!(row.strategy_peak_price, Some(13.0));
    assert_eq!(row.strategy_trough_price, Some(13.0));
    assert_eq!(
        row.graph_state
            .get("highest_since_entry")
            .and_then(|value| value.as_f64()),
        Some(13.0)
    );
    assert_eq!(
        row.graph_state
            .get("lowest_since_entry")
            .and_then(|value| value.as_f64()),
        Some(13.0)
    );
}

}
