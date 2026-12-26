//! Technical indicators (pure functions over price series).
//!
//! All functions return aligned-to-input vectors:
//!   - `result.len() == values.len()`
//!   - Initial entries are `f64::NAN` when not yet computable.
//! This makes downstream evaluation indexing trivial — `series[i]` corresponds
//! to the same bar as `close[i]`.
//!
//! Module-wide dead-code suppression is intentionally rejected: compatibility
//! anchors stay explicit and genuine orphans are removed when clippy exposes them.

use std::f64::NAN;

use chrono::{DateTime, Datelike, TimeZone, Timelike};

use crate::candle::Candle;

#[path = "indicators_ma.rs"]
mod moving_averages;
pub use moving_averages::{alma, dema, frama, hma, kama, lwma, t3, tema, trima, vidya, wma, zlema};

#[path = "indicators_momentum.rs"]
mod momentum_oscillators;
pub use momentum_oscillators::{ao, bop, chop, cmo, coppock, dpo, fisher, logr, mass_index, trix};

#[path = "indicators_selected.rs"]
mod selected_oscillators;
pub use selected_oscillators::{kst, ppo, regression, schaff, stochrsi, tsi, ultosc};
#[path = "indicators_volume.rs"]
mod volume_volatility;
pub use volume_volatility::{ad, adxr, adx_output, cho, cmf, force, kvo, mfi, natr, supertrend, supertrend_direction};
#[cfg(test)]
pub use volume_volatility::supertrend_components;

/// Simple Moving Average over `period` bars.
pub fn sma(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    // Finite values only enter `sum`; non-finite values are counted so one NaN in the
    // window yields NaN for that window and the sum recovers once it leaves the window.
    let mut sum = 0.0;
    let mut non_finite = 0usize;
    for (i, &v) in values.iter().enumerate() {
        if v.is_finite() {
            sum += v;
        } else {
            non_finite += 1;
        }
        if i >= period {
            let old = values[i - period];
            if old.is_finite() {
                sum -= old;
            } else {
                non_finite -= 1;
            }
        }
        if i + 1 >= period && non_finite == 0 {
            out[i] = sum / period as f64;
        }
    }
    out
}

/// Exponential Moving Average. Seed is the first SMA(period) value (standard convention).
pub fn ema(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    let k = 2.0 / (period as f64 + 1.0);
    let seed: f64 = values[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = seed;
    for i in period..n {
        out[i] = values[i] * k + out[i - 1] * (1.0 - k);
    }
    out
}

/// Relative Strength Index (Wilder).
pub fn rsi(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || n <= period {
        return out;
    }
    let mut gain = 0.0;
    let mut loss = 0.0;
    for i in 1..=period {
        let d = values[i] - values[i - 1];
        if d >= 0.0 {
            gain += d;
        } else {
            loss -= d;
        }
    }
    let mut avg_g = gain / period as f64;
    let mut avg_l = loss / period as f64;
    out[period] = rsi_value(avg_g, avg_l);
    for i in (period + 1)..n {
        let d = values[i] - values[i - 1];
        let g = if d > 0.0 { d } else { 0.0 };
        let l = if d < 0.0 { -d } else { 0.0 };
        avg_g = (avg_g * (period as f64 - 1.0) + g) / period as f64;
        avg_l = (avg_l * (period as f64 - 1.0) + l) / period as f64;
        out[i] = rsi_value(avg_g, avg_l);
    }
    out
}

fn rsi_value(avg_g: f64, avg_l: f64) -> f64 {
    if avg_l == 0.0 {
        return 100.0;
    }
    let rs = avg_g / avg_l;
    100.0 - 100.0 / (1.0 + rs)
}

pub struct Macd {
    pub macd: Vec<f64>,
    pub signal: Vec<f64>,
    pub hist: Vec<f64>,
}

/// MACD = EMA(fast) - EMA(slow); signal = EMA(MACD, signal_period); hist = MACD - signal.
pub fn macd(values: &[f64], fast: usize, slow: usize, signal_p: usize) -> Macd {
    let n = values.len();
    let efast = ema(values, fast);
    let eslow = ema(values, slow);
    let mut line = vec![NAN; n];
    for i in 0..n {
        if !efast[i].is_nan() && !eslow[i].is_nan() {
            line[i] = efast[i] - eslow[i];
        }
    }
    // Build a contiguous slice of line values for signal-EMA seeding.
    let start = line.iter().position(|v| !v.is_nan()).unwrap_or(n);
    let mut sig = vec![NAN; n];
    if start < n {
        let tail: Vec<f64> = line[start..].to_vec();
        let sig_tail = ema(&tail, signal_p);
        for (i, v) in sig_tail.iter().enumerate() {
            sig[start + i] = *v;
        }
    }
    let mut hist = vec![NAN; n];
    for i in 0..n {
        if !line[i].is_nan() && !sig[i].is_nan() {
            hist[i] = line[i] - sig[i];
        }
    }
    Macd {
        macd: line,
        signal: sig,
        hist,
    }
}

pub struct BBands {
    pub upper: Vec<f64>,
    pub middle: Vec<f64>,
    pub lower: Vec<f64>,
}

/// Bollinger Bands: middle=SMA(p), upper=middle+std*σ, lower=middle-std*σ.
pub fn bbands(values: &[f64], period: usize, std: f64) -> BBands {
    let n = values.len();
    let middle = sma(values, period);
    let mut upper = vec![NAN; n];
    let mut lower = vec![NAN; n];
    if period == 0 || period > n {
        return BBands {
            upper,
            middle,
            lower,
        };
    }
    for i in (period - 1)..n {
        let slice = &values[i + 1 - period..=i];
        let mean = middle[i];
        let var = slice.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / period as f64;
        let s = var.sqrt();
        upper[i] = mean + std * s;
        lower[i] = mean - std * s;
    }
    BBands {
        upper,
        middle,
        lower,
    }
}

/// Average True Range (Wilder).
pub fn atr(high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut tr = vec![NAN; n];
    if n == 0 || high.len() != n || low.len() != n {
        return tr;
    }
    tr[0] = high[0] - low[0];
    for i in 1..n {
        let a = high[i] - low[i];
        let b = (high[i] - close[i - 1]).abs();
        let c = (low[i] - close[i - 1]).abs();
        tr[i] = a.max(b).max(c);
    }
    // Wilder smoothing of TR / period
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    let init: f64 = tr[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = init;
    for i in period..n {
        out[i] = (out[i - 1] * (period as f64 - 1.0) + tr[i]) / period as f64;
    }
    out
}

/// ATR trailing stop = shifted rolling high - ATR * multiplier.
pub fn atr_trailing_stop(
    candles: &[Candle],
    atr_period: usize,
    lookback_bars: usize,
    multiplier: f64,
    offset_bars: usize,
) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if n == 0 || atr_period == 0 || lookback_bars == 0 || offset_bars == 0 {
        return out;
    }

    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let refs = shifted_rolling_high(&high, lookback_bars, offset_bars);
    let atr_values = atr(&high, &low, &close, atr_period);

    for i in 0..n {
        let ref_high = refs[i];
        let atr_value = atr_values[i];
        if ref_high.is_nan() || atr_value.is_nan() {
            continue;
        }
        out[i] = ref_high - atr_value * multiplier;
    }

    out
}

/// Stochastic %K = (close - min(low,p)) / (max(high,p) - min(low,p)) * 100.
/// Returns (k, d) where d is SMA of k over `d_period`.
pub fn stoch(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    k_period: usize,
    d_period: usize,
) -> (Vec<f64>, Vec<f64>) {
    stoch_slow(high, low, close, k_period, d_period, 1)
}

/// Fast (`smooth_k <= 1`) / Slow stochastic: slow %K = SMA(fast %K, smooth_k), %D = SMA(slow %K, d_period).
pub fn stoch_slow(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    k_period: usize,
    d_period: usize,
    smooth_k: usize,
) -> (Vec<f64>, Vec<f64>) {
    let n = close.len();
    let mut k = vec![NAN; n];
    if k_period == 0 || k_period > n || high.len() != n || low.len() != n {
        return (k, vec![NAN; n]);
    }
    for i in (k_period - 1)..n {
        let hh = high[i + 1 - k_period..=i]
            .iter()
            .cloned()
            .fold(f64::MIN, f64::max);
        let ll = low[i + 1 - k_period..=i]
            .iter()
            .cloned()
            .fold(f64::MAX, f64::min);
        let range = hh - ll;
        k[i] = if range == 0.0 {
            50.0
        } else {
            (close[i] - ll) / range * 100.0
        };
    }
    let slow_k = if smooth_k <= 1 {
        k
    } else {
        stoch_sma_tail(&k, smooth_k)
    };
    let d = stoch_sma_tail(&slow_k, d_period);
    (slow_k, d)
}

/// SMA over the finite tail of `values` (leading NaN warm-up is skipped, not averaged).
fn stoch_sma_tail(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let start = values.iter().position(|v| !v.is_nan()).unwrap_or(n);
    let mut out = vec![NAN; n];
    if start < n {
        let tail: Vec<f64> = values[start..].to_vec();
        let t = sma(&tail, period);
        for (i, value) in t.iter().enumerate() {
            out[start + i] = *value;
        }
    }
    out
}

/// ADX and its selectors share the LEAN 17744 state/readiness implementation.
pub fn adx(high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vec<f64> {
    adx_output(high, low, close, period, "adx")
}

/// Rate of Change in percent. Example: 10 means +10%.
pub fn roc(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period >= n {
        return out;
    }
    for i in period..n {
        let base = values[i - period];
        if base != 0.0 {
            out[i] = (values[i] / base - 1.0) * 100.0;
        }
    }
    out
}

/// Momentum as percent price change against N bars ago (LEAN `MomentumPercent`).
/// Example: `10 -> 15` over `period` = `50.0` (+50%). A zero or non-finite base
/// (or current value) leaves `NAN` so callers fail closed.
pub fn momentum(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period >= n {
        return out;
    }
    for i in period..n {
        let base = values[i - period];
        let cur = values[i];
        if base.is_finite() && cur.is_finite() && base != 0.0 {
            out[i] = (cur - base) / base * 100.0;
        }
    }
    out
}

/// Internal Bar Strength in 0..1 range.
pub fn ibs(high: &[f64], low: &[f64], close: &[f64]) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if high.len() != n || low.len() != n {
        return out;
    }
    for i in 0..n {
        let range = high[i] - low[i];
        out[i] = if range.abs() < f64::EPSILON {
            0.5
        } else {
            (close[i] - low[i]) / range
        };
    }
    out
}

/// Rolling volume-weighted average of the typical price `(high + low + close) / 3`.
pub fn vwap(candles: &[Candle], period: usize) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }

    let mut price_volume_sum = 0.0;
    let mut volume_sum = 0.0;
    for i in 0..n {
        let typical = (candles[i].high + candles[i].low + candles[i].close) / 3.0;
        price_volume_sum += typical * candles[i].volume;
        volume_sum += candles[i].volume;
        if i >= period {
            let expired = &candles[i - period];
            let expired_typical = (expired.high + expired.low + expired.close) / 3.0;
            price_volume_sum -= expired_typical * expired.volume;
            volume_sum -= expired.volume;
        }
        if i + 1 >= period && volume_sum.abs() > f64::EPSILON {
            out[i] = price_volume_sum / volume_sum;
        }
    }
    out
}

/// Session-reset VWAP of the typical price. Cumulative sums restart whenever the
/// market-local trading-day key (`session_day_key`) changes against the previous bar.
pub fn session_vwap_with_context(
    candles: &[Candle],
    ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
) -> Vec<f64> {
    let tz = ctx
        .map(|c| c.market_tz)
        .unwrap_or(crate::indicator_context::MarketTimezone::Kr);
    let n = candles.len();
    let mut out = vec![NAN; n];
    let (mut cum_pv, mut cum_vol) = (0.0, 0.0);
    let mut day = None;
    for i in 0..n {
        let key = crate::indicator_context::session_day_key(candles[i].ts, tz);
        if i == 0 || key != day {
            day = key;
            cum_pv = 0.0;
            cum_vol = 0.0;
        }
        let typical = (candles[i].high + candles[i].low + candles[i].close) / 3.0;
        cum_pv += typical * candles[i].volume;
        cum_vol += candles[i].volume;
        out[i] = if cum_vol > f64::EPSILON { cum_pv / cum_vol } else { NAN };
    }
    out
}

/// Bollinger %B = (value - lower) / (upper - lower); flat or undefined bands give NaN.
pub fn bb_percent_b(values: &[f64], period: usize, k: f64) -> Vec<f64> {
    let b = bbands(values, period, k);
    (0..values.len())
        .map(|i| {
            let width = b.upper[i] - b.lower[i];
            if width.is_nan() || width <= f64::EPSILON {
                NAN
            } else {
                (values[i] - b.lower[i]) / width
            }
        })
        .collect()
}

/// Bollinger bandwidth in percent = (upper - lower) / middle * 100.
pub fn bb_bandwidth(values: &[f64], period: usize, k: f64) -> Vec<f64> {
    let b = bbands(values, period, k);
    (0..values.len())
        .map(|i| {
            let mid = b.middle[i];
            if mid.is_nan() || b.upper[i].is_nan() || mid.abs() <= f64::EPSILON {
                NAN
            } else {
                (b.upper[i] - b.lower[i]) / mid * 100.0
            }
        })
        .collect()
}

/// EMA of volume (SMA seed).
pub fn volume_ema(volume: &[f64], period: usize) -> Vec<f64> {
    ema(volume, period)
}

/// Turnover = close * volume; `period > 1` averages it with an SMA.
pub fn turnover(candles: &[Candle], period: usize) -> Vec<f64> {
    if period == 0 {
        return vec![NAN; candles.len()];
    }
    let raw: Vec<f64> = candles.iter().map(|c| c.close * c.volume).collect();
    if period <= 1 {
        raw
    } else {
        sma(&raw, period)
    }
}

/// KIS daily investor-flow indicator (`foreign_net_buy` / `inst_net_buy` /
/// `retail_net_buy`, optionally suffixed `_qty` / `_consecutive`) aligned to
/// `candles`. Visibility is lookahead-free: a daily bar on KST date `D` sees rows
/// `<= D`; an intraday bar sees rows `< D` before 15:40 KST (KIS publishes the day
/// after the close) and rows `<= D` from 15:40.
pub fn investor_flow_indicator_series(
    candles: &[Candle],
    intraday: bool,
    flow_rows: &[crate::graph_runtime::model::RuntimeInvestorFlowRow],
    name: &str,
    period: usize,
) -> Vec<f64> {
    let (subject, kind) = match name.strip_suffix("_consecutive") {
        Some(base) => (base, 2),
        None => match name.strip_suffix("_qty") {
            Some(base) => (base, 1),
            None => (name, 0),
        },
    };
    let pick = |r: &crate::graph_runtime::model::RuntimeInvestorFlowRow| match (subject, kind) {
        ("foreign_net_buy", 1) => r.foreign_qty,
        ("foreign_net_buy", _) => r.foreign_amount,
        ("inst_net_buy", 1) => r.inst_qty,
        ("inst_net_buy", _) => r.inst_amount,
        ("retail_net_buy", 1) => r.retail_qty,
        ("retail_net_buy", _) => r.retail_amount,
        _ => NAN,
    };
    let kst = crate::util::kst_offset();
    // Daily/period bars are labeled by UTC date: the daily store's 00:00 UTC and
    // the 16:00 UTC visibility shift used under an intraday base both fall on the
    // bar's own date D. Reading the KST date turned the shifted bar into D+1 and
    // leaked the next day's flow. Intraday bars keep the KST clock plus the 15:40
    // KIS publish cutoff.
    let daily_day = |ts: i64| {
        chrono::DateTime::from_timestamp(ts, 0).map(|at| at.format("%Y%m%d").to_string())
    };
    candles
        .iter()
        .map(|c| {
            let (day, before_publish) = if intraday {
                let Some(local) = kst.timestamp_opt(c.ts, 0).single() else { return NAN };
                let hhmm = local.hour() * 100 + local.minute();
                (local.format("%Y%m%d").to_string(), hhmm < 1540)
            } else {
                let Some(day) = daily_day(c.ts) else { return NAN };
                (day, false)
            };
            let visible = flow_rows.partition_point(|r| {
                if before_publish { r.date.as_str() < day.as_str() } else { r.date.as_str() <= day.as_str() }
            });
            if visible == 0 {
                return NAN;
            }
            let idx = visible - 1;
            if kind == 2 {
                let mut count = 0.0;
                for r in flow_rows[..=idx].iter().rev() {
                    let v = pick(r);
                    if v.is_nan() {
                        return NAN;
                    }
                    if v <= 0.0 {
                        break;
                    }
                    count += 1.0;
                }
                return count;
            }
            if period == 0 || idx + 1 < period {
                return NAN;
            }
            let window = &flow_rows[idx + 1 - period..=idx];
            let mut sum = 0.0;
            for r in window {
                let v = pick(r);
                if !v.is_finite() {
                    return NAN;
                }
                sum += v;
            }
            sum
        })
        .collect()
}

/// Rolling population variance over closing values.
pub fn variance(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    for i in (period - 1)..n {
        let window = &values[i + 1 - period..=i];
        let mean = window.iter().sum::<f64>() / period as f64;
        out[i] = window
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f64>()
            / period as f64;
    }
    out
}

/// Rolling population standard deviation over closing values.
pub fn stddev(values: &[f64], period: usize) -> Vec<f64> {
    variance(values, period)
        .into_iter()
        .map(|value| value.sqrt())
        .collect()
}

/// Disparity index: close divided by its SMA, expressed as a percentage.
pub fn disparity(values: &[f64], period: usize) -> Vec<f64> {
    let average = sma(values, period);
    values
        .iter()
        .zip(average)
        .map(|(value, mean)| {
            if mean.is_nan() || mean.abs() <= f64::EPSILON {
                NAN
            } else {
                value / mean * 100.0
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "minute_repro_tests.rs"]
mod minute_repro_tests;
#[cfg(test)]
#[path = "indicator_tests.rs"]
mod test_suite;

/// Absolute Price Oscillator: fast EMA minus slow EMA.
pub fn apo(values: &[f64], fast: usize, slow: usize) -> Vec<f64> {
    let fast_values = ema(values, fast);
    let slow_values = ema(values, slow);
    fast_values
        .into_iter()
        .zip(slow_values)
        .map(|(fast_value, slow_value)| {
            if fast_value.is_nan() || slow_value.is_nan() {
                NAN
            } else {
                fast_value - slow_value
            }
        })
        .collect()
}

/// Midpoint of the rolling highest and lowest closing values.
pub fn midpoint(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    for i in (period - 1)..n {
        let window = &values[i + 1 - period..=i];
        let highest = window.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let lowest = window.iter().copied().fold(f64::INFINITY, f64::min);
        out[i] = (highest + lowest) / 2.0;
    }
    out
}

/// Commodity Channel Index based on typical price and mean absolute deviation.
pub fn cci(high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n || high.len() != n || low.len() != n {
        return out;
    }
    let typical = (0..n)
        .map(|i| (high[i] + low[i] + close[i]) / 3.0)
        .collect::<Vec<_>>();
    for i in (period - 1)..n {
        let window = &typical[i + 1 - period..=i];
        let mean = window.iter().sum::<f64>() / period as f64;
        let deviation =
            window.iter().map(|value| (value - mean).abs()).sum::<f64>() / period as f64;
        if deviation > f64::EPSILON {
            out[i] = (typical[i] - mean) / (0.015 * deviation);
        }
    }
    out
}

/// Williams %R in the conventional -100..0 range.
pub fn williams_r(high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n || high.len() != n || low.len() != n {
        return out;
    }
    for i in (period - 1)..n {
        let highest = high[i + 1 - period..=i]
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let lowest = low[i + 1 - period..=i]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let range = highest - lowest;
        if range > f64::EPSILON {
            out[i] = -100.0 * (highest - close[i]) / range;
        }
    }
    out
}

/// Midpoint of the rolling highest high and lowest low.
pub fn midprice(high: &[f64], low: &[f64], period: usize) -> Vec<f64> {
    let n = high.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n || low.len() != n {
        return out;
    }
    for i in (period - 1)..n {
        let highest = high[i + 1 - period..=i]
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let lowest = low[i + 1 - period..=i]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        out[i] = (highest + lowest) / 2.0;
    }
    out
}

/// Aroon Up/Down. The most recent equal extreme wins.
pub fn aroon_line(values: &[f64], period: usize, highest: bool) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period >= n {
        return out;
    }
    for i in period..n {
        let start = i - period;
        let mut extreme_index = start;
        for index in (start + 1)..=i {
            let replaces = if highest {
                values[index] >= values[extreme_index]
            } else {
                values[index] <= values[extreme_index]
            };
            if replaces {
                extreme_index = index;
            }
        }
        let bars_since = i - extreme_index;
        out[i] = 100.0 * (period - bars_since) as f64 / period as f64;
    }
    out
}

/// Aroon oscillator using independently configured up/down periods.
pub fn aroon(high: &[f64], low: &[f64], up_period: usize, down_period: usize) -> Vec<f64> {
    let up = aroon_line(high, up_period, true);
    let down = aroon_line(low, down_period, false);
    up.into_iter()
        .zip(down)
        .map(|(up_value, down_value)| {
            if up_value.is_nan() || down_value.is_nan() {
                NAN
            } else {
                up_value - down_value
            }
        })
        .collect()
}

pub struct PriceChannel {
    pub upper: Vec<f64>,
    pub middle: Vec<f64>,
    pub lower: Vec<f64>,
}

/// Donchian channel over rolling highs and lows.
pub fn donchian(high: &[f64], low: &[f64], period: usize) -> PriceChannel {
    let upper = rolling_high(high, period);
    let lower = rolling_low(low, period);
    let middle = upper
        .iter()
        .zip(&lower)
        .map(|(upper_value, lower_value)| {
            if upper_value.is_nan() || lower_value.is_nan() {
                NAN
            } else {
                (upper_value + lower_value) / 2.0
            }
        })
        .collect();
    PriceChannel {
        upper,
        middle,
        lower,
    }
}

/// Keltner channel: EMA(close) plus/minus ATR times multiplier.
pub fn keltner(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    period: usize,
    multiplier: f64,
) -> PriceChannel {
    let middle = ema(close, period);
    let ranges = atr(high, low, close, period);
    let upper = middle
        .iter()
        .zip(&ranges)
        .map(|(mean, range)| mean + multiplier * range)
        .collect();
    let lower = middle
        .iter()
        .zip(&ranges)
        .map(|(mean, range)| mean - multiplier * range)
        .collect();
    PriceChannel {
        upper,
        middle,
        lower,
    }
}

/// Acceleration bands smoothed with an SMA over the configured period.
pub fn accbands(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    period: usize,
    width: f64,
) -> PriceChannel {
    let n = close.len();
    if high.len() != n || low.len() != n {
        return PriceChannel {
            upper: vec![NAN; n],
            middle: vec![NAN; n],
            lower: vec![NAN; n],
        };
    }
    let mut raw_upper = vec![NAN; n];
    let mut raw_lower = vec![NAN; n];
    for i in 0..n {
        let sum = high[i] + low[i];
        if sum.abs() > f64::EPSILON {
            let factor = width * (high[i] - low[i]) / sum;
            raw_upper[i] = high[i] * (1.0 + factor);
            raw_lower[i] = low[i] * (1.0 - factor);
        }
    }
    PriceChannel {
        upper: sma(&raw_upper, period),
        middle: sma(close, period),
        lower: sma(&raw_lower, period),
    }
}

pub struct Vortex {
    pub plus: Vec<f64>,
    pub minus: Vec<f64>,
}

/// Vortex +VI/-VI over `period` completed high/low transitions.
pub fn vortex(high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vortex {
    let n = close.len();
    let mut plus = vec![NAN; n];
    let mut minus = vec![NAN; n];
    if period == 0 || n <= period || high.len() != n || low.len() != n {
        return Vortex { plus, minus };
    }
    let mut plus_move = vec![0.0; n];
    let mut minus_move = vec![0.0; n];
    let mut true_range = vec![0.0; n];
    for i in 1..n {
        plus_move[i] = (high[i] - low[i - 1]).abs();
        minus_move[i] = (low[i] - high[i - 1]).abs();
        true_range[i] = (high[i] - low[i])
            .max((high[i] - close[i - 1]).abs())
            .max((low[i] - close[i - 1]).abs());
    }
    for i in period..n {
        let start = i + 1 - period;
        let range_sum = true_range[start..=i].iter().sum::<f64>();
        if range_sum > f64::EPSILON {
            plus[i] = plus_move[start..=i].iter().sum::<f64>() / range_sum;
            minus[i] = minus_move[start..=i].iter().sum::<f64>() / range_sum;
        }
    }
    Vortex { plus, minus }
}

/// Confirmed swing pivot price. A candidate is published only on the bar where
/// all `right_bars` have closed, then held until the next confirmed pivot.
pub fn pivot(values: &[f64], left_bars: usize, right_bars: usize, highest: bool) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if left_bars == 0 || right_bars == 0 || n <= left_bars + right_bars {
        return out;
    }
    let mut confirmed = NAN;
    for confirmation in (left_bars + right_bars)..n {
        let candidate = confirmation - right_bars;
        let value = values[candidate];
        let left = &values[candidate - left_bars..candidate];
        let right = &values[candidate + 1..=confirmation];
        let is_pivot = if highest {
            left.iter().all(|other| value > *other) && right.iter().all(|other| value >= *other)
        } else {
            left.iter().all(|other| value < *other) && right.iter().all(|other| value <= *other)
        };
        if is_pivot {
            confirmed = value;
        }
        out[confirmation] = confirmed;
    }
    out
}

/// On-Balance Volume, seeded at zero on the first bar.
pub fn obv(close: &[f64], volume: &[f64]) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if n == 0 || volume.len() != n {
        return out;
    }
    out[0] = 0.0;
    for i in 1..n {
        out[i] = out[i - 1]
            + if close[i] > close[i - 1] {
                volume[i]
            } else if close[i] < close[i - 1] {
                -volume[i]
            } else {
                0.0
            };
    }
    out
}

/// Minute OBV: resets to 0.0 on the first bar of each market-local trading day
/// (`session_day_key` changes against the previous bar of the input line) and
/// accumulates only inside that day. The reference point is the session start,
/// so BT and a live window that contains the session start agree bit for bit.
pub(crate) fn obv_session(
    candles: &[Candle],
    tz: crate::indicator_context::MarketTimezone,
) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![f64::NAN; n];
    let mut day = None;
    for i in 0..n {
        let key = crate::indicator_context::session_day_key(candles[i].ts, tz);
        if i == 0 || key != day {
            day = key;
            out[i] = 0.0;
            continue;
        }
        let (close, previous) = (candles[i].close, candles[i - 1].close);
        out[i] = out[i - 1]
            + if close > previous {
                candles[i].volume
            } else if close < previous {
                -candles[i].volume
            } else {
                0.0
            };
    }
    out
}

/// Volume-weighted moving average of closing price.
pub fn vwma(close: &[f64], volume: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n || volume.len() != n {
        return out;
    }
    let mut price_volume_sum = 0.0;
    let mut volume_sum = 0.0;
    let mut non_finite = 0usize;
    let finite_at = |i: usize| close[i].is_finite() && volume[i].is_finite();
    for i in 0..n {
        if finite_at(i) {
            price_volume_sum += close[i] * volume[i];
            volume_sum += volume[i];
        } else {
            non_finite += 1;
        }
        if i >= period {
            let j = i - period;
            if finite_at(j) {
                price_volume_sum -= close[j] * volume[j];
                volume_sum -= volume[j];
            } else {
                non_finite -= 1;
            }
        }
        if i + 1 >= period && non_finite == 0 && volume_sum.abs() > f64::EPSILON {
            out[i] = price_volume_sum / volume_sum;
        }
    }
    out
}

fn sma_from_first_finite(values: &[f64], period: usize) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    let start = values
        .iter()
        .position(|value| value.is_finite())
        .unwrap_or(n);
    if start == n {
        return out;
    }
    let tail = sma(&values[start..], period);
    out[start..].copy_from_slice(&tail);
    out
}

/// Ease of Movement, smoothed by an SMA after the first completed transition.
pub fn eom(high: &[f64], low: &[f64], volume: &[f64], period: usize, scale: f64) -> Vec<f64> {
    let n = high.len();
    let mut raw = vec![NAN; n];
    if n == 0 || low.len() != n || volume.len() != n || period == 0 {
        return raw;
    }
    for i in 1..n {
        if volume[i].abs() <= f64::EPSILON {
            continue;
        }
        let distance = (high[i] + low[i] - high[i - 1] - low[i - 1]) / 2.0;
        raw[i] = distance * (high[i] - low[i]) * scale / volume[i];
    }
    sma_from_first_finite(&raw, period)
}

/// Relative Vigor Index using the conventional 1-2-2-1 four-bar weighting.
pub fn rvi(open: &[f64], high: &[f64], low: &[f64], close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut numerator = vec![NAN; n];
    let mut denominator = vec![NAN; n];
    if period == 0 || open.len() != n || high.len() != n || low.len() != n {
        return numerator;
    }
    for i in 3..n {
        numerator[i] = ((close[i] - open[i])
            + 2.0 * (close[i - 1] - open[i - 1])
            + 2.0 * (close[i - 2] - open[i - 2])
            + (close[i - 3] - open[i - 3]))
            / 6.0;
        denominator[i] = ((high[i] - low[i])
            + 2.0 * (high[i - 1] - low[i - 1])
            + 2.0 * (high[i - 2] - low[i - 2])
            + (high[i - 3] - low[i - 3]))
            / 6.0;
    }
    let numerator = sma_from_first_finite(&numerator, period);
    let denominator = sma_from_first_finite(&denominator, period);
    numerator
        .into_iter()
        .zip(denominator)
        .map(|(top, bottom)| {
            if top.is_nan() || bottom.abs() <= f64::EPSILON {
                NAN
            } else {
                top / bottom
            }
        })
        .collect()
}

pub struct Ichimoku {
    pub tenkan: Vec<f64>,
    pub kijun: Vec<f64>,
    pub senkou_a: Vec<f64>,
    pub senkou_b: Vec<f64>,
    pub chikou: Vec<f64>,
}

/// `out[i] = values[i - shift]`. 앞쪽 `shift` 개는 NAN — 과거만 본다.
fn shift_back(values: &[f64], shift: usize) -> Vec<f64> {
    if shift == 0 {
        return values.to_vec();
    }
    let n = values.len();
    let mut out = vec![NAN; n];
    if shift < n {
        out[shift..].copy_from_slice(&values[..n - shift]);
    }
    out
}

/// 일목균형표 — **봉 `i` 에서 실제로 비교에 쓸 수 있는 값**으로 돌려준다.
///
/// 차트에서는 선행스팬 A·B 를 26봉 **앞으로**, 후행스팬을 26봉 **뒤로** 밀어 그린다.
/// 그 그림 좌표를 그대로 전략에 쓰면 둘 다 틀린다.
///
/// * 후행스팬을 그림대로 두면 봉 `i` 자리의 값이 `종가[i+26]` 이라 **미래참조**다.
/// * 선행스팬을 안 밀면 봉 `i` 에서 26봉 뒤에나 그려질 구름과 가격을 비교하게 되어,
///   "가격이 구름 위" 라는 표준 신호가 아니게 된다.
///
/// 그래서 셋 다 **봉 `i` 에서 눈에 보이는 값**으로 맞춘다(이동폭 = 기준선 기간).
///
/// * 선행스팬 A·B: 봉 `i` 자리에 그려진 구름은 26봉 전에 계산된 값이므로 뒤로 민다
///   → `close > senkou_a && close > senkou_b` 가 그대로 "구름 위" 신호가 된다.
/// * 후행스팬: 봉 `i` 의 후행스팬(=`종가[i]`)이 비교되는 상대는 26봉 전 가격이므로,
///   그 **비교 기준**인 `종가[i-26]` 을 돌려준다 → `close > chikou` 가 그대로
///   "후행스팬이 26봉 전 캔들 위" 신호가 된다.
///
/// 종전에는 후행스팬이 `종가` 그대로여서 `close > chikou` 가 `종가 > 종가`,
/// 즉 **항상 거짓**인 죽은 출력이었다.
///
/// 셋 다 입력이 `[..=i]` 뿐이라 미래참조가 없고 prefix-stable 이다.
pub fn ichimoku(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    tenkan_period: usize,
    kijun_period: usize,
    senkou_b_period: usize,
) -> Ichimoku {
    let tenkan = midprice(high, low, tenkan_period);
    let kijun = midprice(high, low, kijun_period);
    let leading_span_a: Vec<f64> = tenkan
        .iter()
        .zip(&kijun)
        .map(|(tenkan_value, kijun_value)| {
            if tenkan_value.is_nan() || kijun_value.is_nan() {
                NAN
            } else {
                (tenkan_value + kijun_value) / 2.0
            }
        })
        .collect();
    let leading_span_b = midprice(high, low, senkou_b_period);
    let displacement = kijun_period;
    Ichimoku {
        tenkan,
        kijun,
        senkou_a: shift_back(&leading_span_a, displacement),
        senkou_b: shift_back(&leading_span_b, displacement),
        chikou: shift_back(close, displacement),
    }
}

/// Augen price-spike score: one-bar log return normalized by its rolling
/// population standard deviation.
pub fn augen(close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut returns = vec![NAN; n];
    if period == 0 {
        return returns;
    }
    for i in 1..n {
        if close[i] > 0.0 && close[i - 1] > 0.0 {
            returns[i] = (close[i] / close[i - 1]).ln();
        }
    }
    let start = returns
        .iter()
        .position(|value| value.is_finite())
        .unwrap_or(n);
    if start < n {
        let finite_returns = &returns[start..];
        let variances = variance(finite_returns, period);
        for (offset, variance_value) in variances.into_iter().enumerate() {
            let index = start + offset;
            if variance_value > f64::EPSILON {
                returns[index] /= variance_value.sqrt();
            } else {
                returns[index] = NAN;
            }
        }
    }
    returns
}

/// Rolling population standard deviation of one-bar percentage returns.
pub fn volatility_ind(close: &[f64], period: usize) -> Vec<f64> {
    let n = close.len();
    let mut returns = vec![NAN; n];
    if period == 0 {
        return returns;
    }
    for i in 1..n {
        if close[i - 1].abs() > f64::EPSILON {
            returns[i] = (close[i] / close[i - 1] - 1.0) * 100.0;
        }
    }
    let start = returns
        .iter()
        .position(|value| value.is_finite())
        .unwrap_or(n);
    if start == n {
        return returns;
    }
    let tail = stddev(&returns[start..], period);
    returns.fill(NAN);
    returns[start..].copy_from_slice(&tail);
    returns
}

/// Number of consecutive close-to-close moves in the requested direction.
pub fn consecutive(close: &[f64], up: bool) -> Vec<f64> {
    let n = close.len();
    let mut out = vec![NAN; n];
    if n == 0 {
        return out;
    }
    let mut count = 0usize;
    for i in 1..n {
        let matches = if up {
            close[i] > close[i - 1]
        } else {
            close[i] < close[i - 1]
        };
        count = if matches { count + 1 } else { 0 };
        out[i] = count as f64;
    }
    out
}

fn candle_session_key(candle: &Candle) -> Option<(i32, u32, u32)> {
    let ts = DateTime::from_timestamp(candle.ts.checked_add(crate::util::KST_OFFSET_SECS)?, 0)?;
    Some((ts.year(), ts.month(), ts.day()))
}

fn hhmm_in_window(hhmm: usize, allow_after_hhmm: usize, allow_before_hhmm: usize) -> bool {
    match (allow_after_hhmm > 0, allow_before_hhmm > 0) {
        (false, false) => true,
        (true, false) => hhmm >= allow_after_hhmm,
        (false, true) => hhmm <= allow_before_hhmm,
        (true, true) => {
            if allow_after_hhmm <= allow_before_hhmm {
                hhmm >= allow_after_hhmm && hhmm <= allow_before_hhmm
            } else {
                hhmm >= allow_after_hhmm || hhmm <= allow_before_hhmm
            }
        }
    }
}

fn candle_hhmm_in_tz(candle: &Candle, tz: chrono_tz::Tz) -> Option<usize> {
    let local = chrono::Utc.timestamp_opt(candle.ts, 0).single()?.with_timezone(&tz);
    Some((local.hour() as usize) * 100 + local.minute() as usize)
}

fn time_window_guard_components(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    time_window_guard_components_in_tz(
        candles,
        allow_entry_after_hhmm,
        allow_entry_before_hhmm,
        force_exit_at_hhmm,
        allow_overnight,
        None,
    )
}

/// Clock time follows the market's IANA zone (DST included); unknown or absent
/// zone names keep the historical `Asia/Seoul` behaviour.
pub(crate) fn time_window_guard_components_in_tz(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
    timezone: Option<&str>,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let tz = timezone
        .and_then(|z| z.trim().parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Asia::Seoul);
    let n = candles.len();
    let mut allow_entry_out = vec![NAN; n];
    let mut force_exit_out = vec![NAN; n];
    let mut overnight_out = vec![NAN; n];
    if n == 0 {
        return (allow_entry_out, force_exit_out, overnight_out);
    }

    let overnight_value = if allow_overnight { 1.0 } else { 0.0 };
    for (i, candle) in candles.iter().enumerate() {
        let Some(hhmm) = candle_hhmm_in_tz(candle, tz) else {
            continue;
        };
        allow_entry_out[i] =
            if hhmm_in_window(hhmm, allow_entry_after_hhmm, allow_entry_before_hhmm) {
                1.0
            } else {
                0.0
            };
        force_exit_out[i] =
            if !allow_overnight && force_exit_at_hhmm > 0 && hhmm >= force_exit_at_hhmm {
                1.0
            } else {
                0.0
            };
        overnight_out[i] = overnight_value;
    }

    (allow_entry_out, force_exit_out, overnight_out)
}

/// Full opening-range bundle: (high, low, mid, range_pct). The single-output
/// wrappers below are thin views over this; call sites that need several outputs
/// should call this once instead of recomputing the bundle per field.
pub(crate) fn opening_range_components(
    candles: &[Candle],
    opening_bars: usize,
) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = candles.len();
    let mut high_out = vec![NAN; n];
    let mut low_out = vec![NAN; n];
    let mut mid_out = vec![NAN; n];
    let mut range_pct_out = vec![NAN; n];
    if opening_bars == 0 || n == 0 {
        return (high_out, low_out, mid_out, range_pct_out);
    }

    let mut current_session: Option<(i32, u32, u32)> = None;
    let mut session_count = 0usize;
    let mut range_high = NAN;
    let mut range_low = NAN;
    let mut frozen_high = NAN;
    let mut frozen_low = NAN;

    for (i, candle) in candles.iter().enumerate() {
        let session_key = candle_session_key(candle);
        if session_key != current_session {
            current_session = session_key;
            session_count = 0;
            range_high = NAN;
            range_low = NAN;
            frozen_high = NAN;
            frozen_low = NAN;
        }

        session_count += 1;
        if session_count <= opening_bars {
            range_high = if range_high.is_nan() {
                candle.high
            } else {
                range_high.max(candle.high)
            };
            range_low = if range_low.is_nan() {
                candle.low
            } else {
                range_low.min(candle.low)
            };
            if session_count == opening_bars {
                frozen_high = range_high;
                frozen_low = range_low;
            }
        }

        if !frozen_high.is_nan() && !frozen_low.is_nan() {
            high_out[i] = frozen_high;
            low_out[i] = frozen_low;
            mid_out[i] = (frozen_high + frozen_low) / 2.0;
            range_pct_out[i] = if frozen_low > 0.0 {
                (frozen_high - frozen_low) / frozen_low * 100.0
            } else {
                NAN
            };
        }
    }

    (high_out, low_out, mid_out, range_pct_out)
}

/// The US session code (`premarket`/`regular`/`after`/`daytime`) an opening-range
/// calculation must be scoped to, or `None` when the input is not a US intraday
/// selection (Korean/default, unknown code) and the legacy KST path applies.
pub(crate) fn us_opening_session_code(
    session_timezone: Option<&str>,
    market_session: Option<&str>,
) -> Option<&'static str> {
    if session_timezone != Some(crate::us_session::ZONE_NAME) {
        return None;
    }
    let code = market_session?;
    crate::us_session::WINDOWS
        .iter()
        .find(|window| window.code == code)
        .map(|window| window.code)
}

/// Opening range scoped to the selected US session. US intraday bars arrive as one
/// chronological daytime/pre/regular/after line, so the KST-date grouping of
/// [`opening_range_components`] would reset at Korean midnight and fold pre-market
/// bars into the regular opening range. Here only bars whose start lies in the
/// selected session window count; the first `opening_bars` of each ET trading date
/// (daytime rolls into the next date at 20:00) freeze the range. Bars outside the
/// window stay NaN. Anything that is not a US session selection is delegated
/// unchanged to [`opening_range_components`].
pub(crate) fn opening_range_components_for_session(
    candles: &[Candle],
    opening_bars: usize,
    session_timezone: Option<&str>,
    market_session: Option<&str>,
) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let Some(code) = us_opening_session_code(session_timezone, market_session) else {
        return opening_range_components(candles, opening_bars);
    };
    let n = candles.len();
    let mut high_out = vec![f64::NAN; n];
    let mut low_out = vec![f64::NAN; n];
    let mut mid_out = vec![f64::NAN; n];
    let mut range_pct_out = vec![f64::NAN; n];
    if opening_bars == 0 || n == 0 {
        return (high_out, low_out, mid_out, range_pct_out);
    }

    let daytime_start = crate::us_session::WINDOWS
        .iter()
        .filter(|window| window.code == crate::us_session::DAYTIME)
        .map(|window| window.start_min)
        .max()
        .unwrap_or(i32::MAX);
    let mut current_session: Option<chrono::NaiveDate> = None;
    let mut session_count = 0usize;
    let mut range_high = f64::NAN;
    let mut range_low = f64::NAN;
    let mut frozen_high = f64::NAN;
    let mut frozen_low = f64::NAN;

    for (i, candle) in candles.iter().enumerate() {
        let local = crate::us_session::local_naive_from_epoch(candle.ts);
        let minute = (local.hour() * 60 + local.minute()) as i32;
        let in_window = crate::us_session::WINDOWS.iter().any(|window| {
            window.code == code && (window.start_min..window.end_min).contains(&minute)
        });
        if !in_window {
            continue;
        }
        let mut date = local.date();
        if code == crate::us_session::DAYTIME && minute >= daytime_start {
            if let Some(next) = date.succ_opt() {
                date = next;
            }
        }
        if current_session != Some(date) {
            current_session = Some(date);
            session_count = 0;
            range_high = f64::NAN;
            range_low = f64::NAN;
            frozen_high = f64::NAN;
            frozen_low = f64::NAN;
        }

        session_count += 1;
        if session_count <= opening_bars {
            range_high = if range_high.is_nan() {
                candle.high
            } else {
                range_high.max(candle.high)
            };
            range_low = if range_low.is_nan() {
                candle.low
            } else {
                range_low.min(candle.low)
            };
            if session_count == opening_bars {
                frozen_high = range_high;
                frozen_low = range_low;
            }
        }

        if !frozen_high.is_nan() && !frozen_low.is_nan() {
            high_out[i] = frozen_high;
            low_out[i] = frozen_low;
            mid_out[i] = (frozen_high + frozen_low) / 2.0;
            range_pct_out[i] = if frozen_low > 0.0 {
                (frozen_high - frozen_low) / frozen_low * 100.0
            } else {
                f64::NAN
            };
        }
    }

    (high_out, low_out, mid_out, range_pct_out)
}

pub fn opening_range_high(candles: &[Candle], opening_bars: usize) -> Vec<f64> {
    opening_range_components(candles, opening_bars).0
}

pub fn opening_range_low(candles: &[Candle], opening_bars: usize) -> Vec<f64> {
    opening_range_components(candles, opening_bars).1
}

pub fn opening_range_mid(candles: &[Candle], opening_bars: usize) -> Vec<f64> {
    opening_range_components(candles, opening_bars).2
}

pub fn opening_range_range_pct(candles: &[Candle], opening_bars: usize) -> Vec<f64> {
    opening_range_components(candles, opening_bars).3
}

fn time_window_guard(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
    field: usize,
) -> Vec<f64> {
    let (allow_entry, force_exit, overnight) = time_window_guard_components(
        candles,
        allow_entry_after_hhmm,
        allow_entry_before_hhmm,
        force_exit_at_hhmm,
        allow_overnight,
    );
    match field {
        0 => allow_entry,
        1 => force_exit,
        _ => overnight,
    }
}

pub fn time_window_guard_allow_entry(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
) -> Vec<f64> {
    time_window_guard(
        candles,
        allow_entry_after_hhmm,
        allow_entry_before_hhmm,
        force_exit_at_hhmm,
        allow_overnight,
        0,
    )
}

pub fn time_window_guard_force_exit(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
) -> Vec<f64> {
    time_window_guard(
        candles,
        allow_entry_after_hhmm,
        allow_entry_before_hhmm,
        force_exit_at_hhmm,
        allow_overnight,
        1,
    )
}

pub fn time_window_guard_overnight_allowed(
    candles: &[Candle],
    allow_entry_after_hhmm: usize,
    allow_entry_before_hhmm: usize,
    force_exit_at_hhmm: usize,
    allow_overnight: bool,
) -> Vec<f64> {
    time_window_guard(
        candles,
        allow_entry_after_hhmm,
        allow_entry_before_hhmm,
        force_exit_at_hhmm,
        allow_overnight,
        2,
    )
}

fn rolling_rsi_extreme(values: &[f64], period: usize, lookback: usize, use_min: bool) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || lookback == 0 || n == 0 {
        return out;
    }
    let rsi_values = rsi(values, period);
    for i in (lookback - 1)..n {
        let slice = &rsi_values[i + 1 - lookback..=i];
        if slice.iter().any(|value| value.is_nan()) {
            continue;
        }
        out[i] = if use_min {
            slice.iter().cloned().fold(f64::MAX, f64::min)
        } else {
            slice.iter().cloned().fold(f64::MIN, f64::max)
        };
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn rsi_regime(
    values: &[f64],
    period: usize,
    lookback: usize,
    threshold: f64,
    bull: bool,
) -> Vec<f64> {
    rolling_rsi_extreme(values, period, lookback, bull)
        .into_iter()
        .map(|value| {
            if value.is_nan() {
                NAN
            } else if if bull { value >= threshold } else { value <= threshold } {
                1.0
            } else {
                0.0
            }
        })
        .collect()
}

pub fn rsi_regime_bull(
    values: &[f64],
    period: usize,
    lookback: usize,
    bull_floor: f64,
) -> Vec<f64> {
    rsi_regime(values, period, lookback, bull_floor, true)
}

pub fn rsi_regime_bear(
    values: &[f64],
    period: usize,
    lookback: usize,
    bear_ceiling: f64,
) -> Vec<f64> {
    rsi_regime(values, period, lookback, bear_ceiling, false)
}

fn is_local_pivot(values: &[f64], index: usize, span: usize, low: bool) -> bool {
    if index < span || index + span >= values.len() {
        return false;
    }
    let center = values[index];
    if center.is_nan() {
        return false;
    }
    for (offset, value) in values[index - span..=index + span].iter().enumerate() {
        if offset == span {
            continue;
        }
        if value.is_nan() || if low { *value <= center } else { *value >= center } {
            return false;
        }
    }
    true
}

fn is_local_pivot_low(values: &[f64], index: usize, span: usize) -> bool {
    is_local_pivot(values, index, span, true)
}

fn is_local_pivot_high(values: &[f64], index: usize, span: usize) -> bool {
    is_local_pivot(values, index, span, false)
}

fn macd_divergence_signal(
    values: &[f64],
    fast: usize,
    slow: usize,
    signal_p: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if n == 0 || fast == 0 || slow == 0 || signal_p == 0 || pivot_span == 0 || lookback == 0 {
        return out;
    }
    let Ok(required) = crate::c1_preparation::requirements::macd_divergence(
        lookback as u64,pivot_span as u64,(fast.max(slow)-1) as u64,
    ) else {return out;};
    let macd_line = macd(values, fast, slow, signal_p).macd;
    for i in 0..n {
        if (i + 1) < required as usize || i < pivot_span * 2 {
            continue;
        }
        let start = i + 1 - lookback;
        if macd_line[start..=i].iter().any(|v|!v.is_finite()) {continue;}
        let mut pivots: Vec<usize> = Vec::new();
        // Both confirmation sides are inside this evaluation's known prefix.
        for index in start..=i-pivot_span {
            let pivot_hit = if bullish {
                is_local_pivot_low(values, index, pivot_span)
            } else {
                is_local_pivot_high(values, index, pivot_span)
            };
            if pivot_hit && !macd_line[index].is_nan() {
                pivots.push(index);
            }
        }
        if pivots.len() < 2 {
            out[i] = 0.0;
            continue;
        }
        let left = pivots[pivots.len() - 2];
        let right = pivots[pivots.len() - 1];
        out[i] = if bullish {
            if values[right] < values[left] && macd_line[right] > macd_line[left] {
                1.0
            } else {
                0.0
            }
        } else if values[right] > values[left] && macd_line[right] < macd_line[left] {
            1.0
        } else {
            0.0
        };
    }
    out
}

#[cfg(test)]
pub fn macd_divergence_bull(
    values: &[f64],
    fast: usize,
    slow: usize,
    signal_p: usize,
    pivot_span: usize,
    lookback: usize,
) -> Vec<f64> {
    macd_divergence_signal(values, fast, slow, signal_p, pivot_span, lookback, true)
}

/// `macd_divergence_{bull,bear}` with the minute definition selectable.
pub fn macd_divergence_with(
    values: &[f64],
    fast: usize,
    slow: usize,
    signal_p: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
    minute_from: Option<usize>,
) -> Vec<f64> {
    let Some(eval_from) = minute_from else {
        return macd_divergence_signal(values, fast, slow, signal_p, pivot_span, lookback, bullish);
    };
    if fast == 0 || slow == 0 || signal_p == 0 || pivot_span == 0 || lookback == 0 {
        return vec![f64::NAN; values.len()];
    }
    let window = crate::c1_preparation::requirements::macd_divergence_window(
        fast as u64, slow as u64, pivot_span as u64, lookback as u64,
    ) as usize;
    fixed_window_divergence(values, window, pivot_span, lookback, bullish, true, eval_from, |range| {
        macd(&values[range], fast, slow, signal_p).macd
    })
}

/// `rsi_divergence_{bull,bear}` with the minute definition selectable.
pub fn rsi_divergence_with(
    values: &[f64],
    period: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
    minute_from: Option<usize>,
) -> Vec<f64> {
    let Some(eval_from) = minute_from else {
        return rsi_divergence_signal(values, period, pivot_span, lookback, bullish);
    };
    if period == 0 || pivot_span == 0 || lookback < 2 {
        return vec![f64::NAN; values.len()];
    }
    let window = crate::c1_preparation::requirements::rsi_divergence_window(
        period as u64, pivot_span as u64, lookback as u64,
    ) as usize;
    fixed_window_divergence(values, window, pivot_span, lookback, bullish, false, eval_from, |range| {
        rsi(&values[range], period)
    })
}

/// `stochastic_divergence_{bull,bear}` with the minute definition selectable.
pub fn stochastic_divergence_with(
    candles: &[Candle],
    k_period: usize,
    d_period: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
    minute_from: Option<usize>,
) -> Vec<f64> {
    let Some(eval_from) = minute_from else {
        return stochastic_divergence_signal(candles, k_period, d_period, pivot_span, lookback, bullish);
    };
    if k_period == 0 || d_period == 0 || pivot_span == 0 || lookback < 2 {
        return vec![f64::NAN; candles.len()];
    }
    let window = crate::c1_preparation::requirements::stochastic_divergence_window(
        k_period as u64, d_period as u64, pivot_span as u64, lookback as u64,
    ) as usize;
    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    fixed_window_divergence(&close, window, pivot_span, lookback, bullish, false, eval_from, |range| {
        stoch_direct_d(&high[range.clone()], &low[range.clone()], &close[range], k_period, d_period)
    })
}

/// %K as in [`stoch`], %D as a direct per-window sum (no running cumulative sum,
/// so a float start-point drift cannot differ between two window starts).
fn stoch_direct_d(high: &[f64], low: &[f64], close: &[f64], k_period: usize, d_period: usize) -> Vec<f64> {
    let n = close.len();
    let (k, _) = stoch(high, low, close, k_period, 1);
    let mut d = vec![f64::NAN; n];
    if k_period == 0 || d_period == 0 || n + 1 < k_period + d_period {
        return d;
    }
    for i in (k_period + d_period - 2)..n {
        let sum: f64 = k[i + 1 - d_period..=i].iter().sum();
        d[i] = sum / d_period as f64;
    }
    d
}

/// Minute divergence: at each bar `i` the oscillator is re-seeded from the fixed
/// window `[i + 1 - window ..= i]` and pivots are searched only up to
/// `i - pivot_span` inside that window, so the value depends on exactly `window`
/// bars (identical for a 5,000-bar BT history and a 2,048-bar live window) and
/// can never read a bar after `i`. `i + 1 < window` is not ready (NaN). Bars
/// before `eval_from` are not computed (NaN): the value at `i` never depends on
/// them, so a single-cursor evaluation costs O((n - eval_from) * window).
#[allow(clippy::too_many_arguments)]
fn fixed_window_divergence(
    price: &[f64],
    window: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
    require_finite_line: bool,
    eval_from: usize,
    oscillator: impl Fn(std::ops::Range<usize>) -> Vec<f64>,
) -> Vec<f64> {
    let n = price.len();
    let mut out = vec![f64::NAN; n];
    if window == 0 || window > n || lookback > window {
        return out;
    }
    let rel_i = window - 1;
    if rel_i < pivot_span {
        return out;
    }
    let start = rel_i + 1 - lookback;
    for (i, slot) in out.iter_mut().enumerate().skip((window - 1).max(eval_from)) {
        let range = i + 1 - window..i + 1;
        let line = oscillator(range.clone());
        let prices = &price[range];
        if require_finite_line && line[start..=rel_i].iter().any(|v| !v.is_finite()) {
            continue;
        }
        let pivots: Vec<usize> = (start..=rel_i - pivot_span)
            .filter(|&index| {
                let hit = if bullish {
                    is_local_pivot_low(prices, index, pivot_span)
                } else {
                    is_local_pivot_high(prices, index, pivot_span)
                };
                hit && !line[index].is_nan()
            })
            .collect();
        if pivots.len() < 2 {
            *slot = 0.0;
            continue;
        }
        let (left, right) = (pivots[pivots.len() - 2], pivots[pivots.len() - 1]);
        let hit = if bullish {
            prices[right] < prices[left] && line[right] > line[left]
        } else {
            prices[right] > prices[left] && line[right] < line[left]
        };
        *slot = if hit { 1.0 } else { 0.0 };
    }
    out
}

#[cfg(test)]
pub fn macd_divergence_bear(
    values: &[f64],
    fast: usize,
    slow: usize,
    signal_p: usize,
    pivot_span: usize,
    lookback: usize,
) -> Vec<f64> {
    macd_divergence_signal(values, fast, slow, signal_p, pivot_span, lookback, false)
}

fn rsi_divergence_signal(
    values: &[f64],
    period: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if n == 0 || period == 0 || pivot_span == 0 || lookback < 2 {
        return out;
    }
    let rsi_line = rsi(values, period);
    for i in 0..n {
        if i + 1 < lookback || i < pivot_span * 2 {
            continue;
        }
        let start = i + 1 - lookback;
        let mut pivots: Vec<usize> = Vec::new();
        // Both confirmation sides stay inside the known prefix `..=i`.
        for index in start..=i - pivot_span {
            let pivot_hit = if bullish {
                is_local_pivot_low(values, index, pivot_span)
            } else {
                is_local_pivot_high(values, index, pivot_span)
            };
            if pivot_hit && !rsi_line[index].is_nan() {
                pivots.push(index);
            }
        }
        if pivots.len() < 2 {
            out[i] = 0.0;
            continue;
        }
        let left = pivots[pivots.len() - 2];
        let right = pivots[pivots.len() - 1];
        out[i] = if bullish {
            if values[right] < values[left] && rsi_line[right] > rsi_line[left] {
                1.0
            } else {
                0.0
            }
        } else if values[right] > values[left] && rsi_line[right] < rsi_line[left] {
            1.0
        } else {
            0.0
        };
    }
    out
}

fn stochastic_divergence_signal(
    candles: &[Candle],
    k_period: usize,
    d_period: usize,
    pivot_span: usize,
    lookback: usize,
    bullish: bool,
) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if n == 0 || k_period == 0 || d_period == 0 || pivot_span == 0 || lookback < 2 {
        return out;
    }
    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let stoch_line = stoch(&high, &low, &close, k_period, d_period).1;
    for i in 0..n {
        if i + 1 < lookback || i < pivot_span * 2 {
            continue;
        }
        let start = i + 1 - lookback;
        let mut pivots: Vec<usize> = Vec::new();
        for index in start..=i - pivot_span {
            let pivot_hit = if bullish {
                is_local_pivot_low(&close, index, pivot_span)
            } else {
                is_local_pivot_high(&close, index, pivot_span)
            };
            if pivot_hit && !stoch_line[index].is_nan() {
                pivots.push(index);
            }
        }
        if pivots.len() < 2 {
            out[i] = 0.0;
            continue;
        }
        let left = pivots[pivots.len() - 2];
        let right = pivots[pivots.len() - 1];
        out[i] = if bullish {
            if close[right] < close[left] && stoch_line[right] > stoch_line[left] {
                1.0
            } else {
                0.0
            }
        } else if close[right] > close[left] && stoch_line[right] < stoch_line[left] {
            1.0
        } else {
            0.0
        };
    }
    out
}

#[cfg(test)]
pub fn stochastic_divergence_bull(
    candles: &[Candle],
    k_period: usize,
    d_period: usize,
    pivot_span: usize,
    lookback: usize,
) -> Vec<f64> {
    stochastic_divergence_signal(candles, k_period, d_period, pivot_span, lookback, true)
}

#[cfg(test)]
pub fn stochastic_divergence_bear(
    candles: &[Candle],
    k_period: usize,
    d_period: usize,
    pivot_span: usize,
    lookback: usize,
) -> Vec<f64> {
    stochastic_divergence_signal(candles, k_period, d_period, pivot_span, lookback, false)
}

type AdaptiveExitComponents = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);

/// Full adaptive-exit bundle: (trail_level, inhibit_exit, allow_exit,
/// overheat_exit, bull_mode, trail_pct). Single-output wrappers below are thin
/// views over this; multi-output call sites should call this once.
pub(crate) fn adaptive_exit_components(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> AdaptiveExitComponents {
    let n = candles.len();
    let mut trail_level = vec![NAN; n];
    let mut inhibit_exit = vec![NAN; n];
    let mut allow_exit = vec![NAN; n];
    let mut overheat_exit_out = vec![NAN; n];
    let mut bull_mode_out = vec![NAN; n];
    let mut trail_pct_out = vec![NAN; n];
    if n == 0
        || lookback == 0
        || offset == 0
        || trend_period == 0
        || rsi_period == 0
        || regime_lookback == 0
    {
        return (
            trail_level,
            inhibit_exit,
            allow_exit,
            overheat_exit_out,
            bull_mode_out,
            trail_pct_out,
        );
    }

    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let ref_high = shifted_rolling_high(&high, lookback, offset);
    let trend_ema = ema(&close, trend_period);
    let rsi_values = rsi(&close, rsi_period);
    let bull_regime = rsi_regime_bull(&close, rsi_period, regime_lookback, bull_floor);

    for i in 0..n {
        if ref_high[i].is_nan()
            || trend_ema[i].is_nan()
            || rsi_values[i].is_nan()
            || bull_regime[i].is_nan()
        {
            continue;
        }

        let bull_mode = if bull_regime[i] > 0.5 && close[i] >= trend_ema[i] {
            1.0
        } else {
            0.0
        };
        let trail_pct = if bull_mode > 0.5 {
            bull_trail_pct
        } else {
            base_trail_pct
        };
        let allow = if bull_mode > 0.5 { 0.0 } else { 1.0 };

        trail_level[i] = ref_high[i] * (1.0 - trail_pct / 100.0);
        inhibit_exit[i] = bull_mode;
        allow_exit[i] = allow;
        overheat_exit_out[i] = if allow > 0.5 && rsi_values[i] >= overheat_rsi {
            1.0
        } else {
            0.0
        };
        bull_mode_out[i] = bull_mode;
        trail_pct_out[i] = trail_pct;
    }

    (
        trail_level,
        inhibit_exit,
        allow_exit,
        overheat_exit_out,
        bull_mode_out,
        trail_pct_out,
    )
}

#[allow(clippy::too_many_arguments)]
fn adaptive_exit_field(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
    field: usize,
) -> Vec<f64> {
    let (
        trail_level,
        inhibit_exit,
        allow_exit,
        overheat_exit,
        bull_mode,
        trail_pct,
    ) = adaptive_exit_components(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
    );
    match field {
        0 => trail_level,
        1 => inhibit_exit,
        2 => allow_exit,
        3 => overheat_exit,
        4 => bull_mode,
        _ => trail_pct,
    }
}

pub fn adaptive_exit_trail_level(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        0,
    )
}

pub fn adaptive_exit_inhibit_exit(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        1,
    )
}

pub fn adaptive_exit_allow_exit(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        2,
    )
}

pub fn adaptive_exit_overheat_exit(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        3,
    )
}

pub fn adaptive_exit_bull_mode(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        4,
    )
}

pub fn adaptive_exit_trail_pct(
    candles: &[Candle],
    lookback: usize,
    offset: usize,
    trend_period: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    base_trail_pct: f64,
    bull_trail_pct: f64,
    overheat_rsi: f64,
) -> Vec<f64> {
    adaptive_exit_field(
        candles,
        lookback,
        offset,
        trend_period,
        rsi_period,
        regime_lookback,
        bull_floor,
        base_trail_pct,
        bull_trail_pct,
        overheat_rsi,
        5,
    )
}

/// Full supercycle-regime bundle: (active, score). Single-output wrappers below
/// are thin views over this; multi-output call sites should call this once.
pub(crate) fn supercycle_regime_components(
    candles: &[Candle],
    trend_period: usize,
    slope_lookback: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    atr_period: usize,
    atr_long_period: usize,
    min_atr_ratio: f64,
    volume_period: usize,
    min_volume_ratio: f64,
    min_score: f64,
) -> (Vec<f64>, Vec<f64>) {
    let n = candles.len();
    let mut active = vec![NAN; n];
    let mut score_out = vec![NAN; n];
    if n == 0
        || trend_period == 0
        || slope_lookback == 0
        || rsi_period == 0
        || regime_lookback == 0
        || atr_period == 0
        || atr_long_period == 0
        || volume_period == 0
    {
        return (active, score_out);
    }

    let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
    let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
    let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let volume: Vec<f64> = candles.iter().map(|c| c.volume).collect();
    let trend_ema = ema(&close, trend_period);
    let bull_regime = rsi_regime_bull(&close, rsi_period, regime_lookback, bull_floor);
    let atr_short = atr(&high, &low, &close, atr_period);
    let atr_long = atr(&high, &low, &close, atr_long_period);
    let vol_ratio = volume_ratio(&volume, volume_period, 1);

    for i in 0..n {
        if i < slope_lookback
            || trend_ema[i].is_nan()
            || trend_ema[i - slope_lookback].is_nan()
            || bull_regime[i].is_nan()
            || atr_short[i].is_nan()
            || atr_long[i].is_nan()
            || vol_ratio[i].is_nan()
            || atr_long[i] <= 0.0
        {
            continue;
        }

        let mut score = 0.0;
        if bull_regime[i] > 0.5 {
            score += 1.0;
        }
        if trend_ema[i] > trend_ema[i - slope_lookback] && close[i] >= trend_ema[i] {
            score += 1.0;
        }
        if (atr_short[i] / atr_long[i]) >= min_atr_ratio {
            score += 1.0;
        }
        if vol_ratio[i] >= min_volume_ratio {
            score += 1.0;
        }

        score_out[i] = score;
        active[i] = if score >= min_score { 1.0 } else { 0.0 };
    }

    (active, score_out)
}

#[allow(clippy::too_many_arguments)]
fn supercycle_regime_field(
    candles: &[Candle],
    trend_period: usize,
    slope_lookback: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    atr_period: usize,
    atr_long_period: usize,
    min_atr_ratio: f64,
    volume_period: usize,
    min_volume_ratio: f64,
    min_score: f64,
    field: usize,
) -> Vec<f64> {
    let (active, score) = supercycle_regime_components(
        candles,
        trend_period,
        slope_lookback,
        rsi_period,
        regime_lookback,
        bull_floor,
        atr_period,
        atr_long_period,
        min_atr_ratio,
        volume_period,
        min_volume_ratio,
        min_score,
    );
    if field == 0 { active } else { score }
}

pub fn supercycle_regime_active(
    candles: &[Candle],
    trend_period: usize,
    slope_lookback: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    atr_period: usize,
    atr_long_period: usize,
    min_atr_ratio: f64,
    volume_period: usize,
    min_volume_ratio: f64,
    min_score: f64,
) -> Vec<f64> {
    supercycle_regime_field(
        candles,
        trend_period,
        slope_lookback,
        rsi_period,
        regime_lookback,
        bull_floor,
        atr_period,
        atr_long_period,
        min_atr_ratio,
        volume_period,
        min_volume_ratio,
        min_score,
        0,
    )
}

pub fn supercycle_regime_score(
    candles: &[Candle],
    trend_period: usize,
    slope_lookback: usize,
    rsi_period: usize,
    regime_lookback: usize,
    bull_floor: f64,
    atr_period: usize,
    atr_long_period: usize,
    min_atr_ratio: f64,
    volume_period: usize,
    min_volume_ratio: f64,
    min_score: f64,
) -> Vec<f64> {
    supercycle_regime_field(
        candles,
        trend_period,
        slope_lookback,
        rsi_period,
        regime_lookback,
        bull_floor,
        atr_period,
        atr_long_period,
        min_atr_ratio,
        volume_period,
        min_volume_ratio,
        min_score,
        1,
    )
}

/// Daily-or-higher bars are at least ~23h apart (daily UTC-midnight bars are
/// exactly 24h; weekly/monthly bars are further). Intraday series have adjacent
/// same-session bars closer than 20h, so a >=20h minimum gap cleanly separates
/// daily+ from intraday without depending on absolute timestamps.
const DAILY_OR_HIGHER_MIN_GAP_SECS: i64 = 20 * 3600;

fn is_daily_or_higher_series(candles: &[Candle]) -> bool {
    candles.len() >= 2
        && candles
            .windows(2)
            .all(|w| w[1].ts.saturating_sub(w[0].ts) >= DAILY_OR_HIGHER_MIN_GAP_SECS)
}

fn higher_tf_grouped_closes(
    candles: &[Candle],
    group_bars: usize,
) -> (Vec<f64>, Vec<Option<usize>>) {
    let n = candles.len();
    let mut higher_closes = Vec::new();
    let mut mapping = vec![None; n];
    if n == 0 || group_bars == 0 {
        return (higher_closes, mapping);
    }

    // Daily-and-higher bars roll continuously every `group_bars` bars; resetting
    // by calendar date would clear every single daily bar before a 5-bar bucket
    // could complete. Intraday bars keep the session-reset definition.
    let reset_by_session = !is_daily_or_higher_series(candles);
    let mut current_session: Option<(i32, u32)> = None;
    let mut bucket_count = 0usize;
    let mut last_completed: Option<usize> = None;
    for (i, candle) in candles.iter().enumerate() {
        if reset_by_session {
            let session_key =
                DateTime::from_timestamp(candle.ts, 0).map(|dt| (dt.year(), dt.ordinal()));
            if session_key != current_session {
                current_session = session_key;
                bucket_count = 0;
            }
        }
        bucket_count += 1;
        if bucket_count == group_bars {
            higher_closes.push(candle.close);
            last_completed = Some(higher_closes.len() - 1);
            bucket_count = 0;
        }
        mapping[i] = last_completed;
    }

    (higher_closes, mapping)
}

/// Minute grouping: buckets are cut per market-local trading day and the first
/// run of the input (a possibly partial session when a live window starts mid
/// session) is discarded, so every completed bucket starts at a session start
/// and BT history and a bounded window group identically after that boundary.
fn higher_tf_grouped_closes_intraday(
    candles: &[Candle],
    group_bars: usize,
    tz: crate::indicator_context::MarketTimezone,
) -> (Vec<f64>, Vec<Option<usize>>) {
    let n = candles.len();
    let mut higher_closes = Vec::new();
    let mut mapping = vec![None; n];
    if n == 0 || group_bars == 0 {
        return (higher_closes, mapping);
    }
    let first_key = crate::indicator_context::session_day_key(candles[0].ts, tz);
    let mut current = first_key;
    let mut in_first_run = true;
    let mut bucket_count = 0usize;
    let mut last_completed: Option<usize> = None;
    for (i, candle) in candles.iter().enumerate() {
        let key = crate::indicator_context::session_day_key(candle.ts, tz);
        if key != current {
            current = key;
            in_first_run = false;
            bucket_count = 0;
        }
        if in_first_run {
            continue;
        }
        bucket_count += 1;
        if bucket_count == group_bars {
            higher_closes.push(candle.close);
            last_completed = Some(higher_closes.len() - 1);
            bucket_count = 0;
        }
        mapping[i] = last_completed;
    }
    (higher_closes, mapping)
}

/// Last value of `f` over each fixed window `[m + 1 - window ..= m]` of `series`
/// (NaN while `m + 1 < window`): a deterministic finite re-seed per higher bar.
fn fixed_window_last(series: &[f64], window: usize, f: impl Fn(&[f64]) -> f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; series.len()];
    if window == 0 {
        return out;
    }
    for m in (window.saturating_sub(1))..series.len() {
        out[m] = f(&series[m + 1 - window..=m]);
    }
    out
}

fn align_higher_tf_series(series: &[f64], mapping: &[Option<usize>], base_len: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; base_len];
    for (index, mapped) in mapping.iter().enumerate() {
        if let Some(series_index) = mapped {
            if let Some(value) = series.get(*series_index) {
                out[index] = *value;
            }
        }
    }
    out
}

type IntradayTz = Option<crate::indicator_context::MarketTimezone>;

/// `Some(tz)` only when the series is intraday and its market is known.
fn intraday_tz(ctx: Option<&crate::indicator_context::IndicatorEvalContext>) -> IntradayTz {
    ctx.filter(|c| c.is_intraday).map(|c| c.market_tz)
}

pub(crate) fn higher_tf_ema_with(
    candles: &[Candle],
    group_bars: usize,
    period: usize,
    ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
) -> Vec<f64> {
    if let Some(tz) = intraday_tz(ctx) {
        let (closes, mapping) = higher_tf_grouped_closes_intraday(candles, group_bars, tz);
        let window = crate::c1_preparation::requirements::higher_tf_ema_window(period as u64) as usize;
        let series = fixed_window_last(&closes, window, |w| {
            ema(w, period).last().copied().unwrap_or(f64::NAN)
        });
        return align_higher_tf_series(&series, &mapping, candles.len());
    }
    let (higher_closes, mapping) = higher_tf_grouped_closes(candles, group_bars);
    let higher_series = ema(&higher_closes, period);
    align_higher_tf_series(&higher_series, &mapping, candles.len())
}

pub(crate) fn higher_tf_rsi_regime_with(
    candles: &[Candle],
    group_bars: usize,
    period: usize,
    lookback: usize,
    threshold: f64,
    bull: bool,
    ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
) -> Vec<f64> {
    let regime = |values: &[f64]| {
        if bull {
            rsi_regime_bull(values, period, lookback, threshold)
        } else {
            rsi_regime_bear(values, period, lookback, threshold)
        }
    };
    if let Some(tz) = intraday_tz(ctx) {
        let (closes, mapping) = higher_tf_grouped_closes_intraday(candles, group_bars, tz);
        let window =
            crate::c1_preparation::requirements::higher_tf_rsi_window(period as u64, lookback as u64) as usize;
        let series = fixed_window_last(&closes, window, |w| regime(w).last().copied().unwrap_or(f64::NAN));
        return align_higher_tf_series(&series, &mapping, candles.len());
    }
    let (higher_closes, mapping) = higher_tf_grouped_closes(candles, group_bars);
    let higher_series = regime(&higher_closes);
    align_higher_tf_series(&higher_series, &mapping, candles.len())
}

fn rolling_extreme(values: &[f64], period: usize, high: bool) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period > n {
        return out;
    }
    for i in (period - 1)..n {
        out[i] = values[i + 1 - period..=i]
            .iter()
            .cloned()
            .fold(
                if high { f64::MIN } else { f64::MAX },
                if high { f64::max } else { f64::min },
            );
    }
    out
}

/// Rolling N-bar high (e.g., 52-week high if N=52*5 daily bars).
pub fn rolling_high(values: &[f64], period: usize) -> Vec<f64> {
    rolling_extreme(values, period, true)
}

pub fn rolling_low(values: &[f64], period: usize) -> Vec<f64> {
    rolling_extreme(values, period, false)
}

pub fn volume_sma(volume: &[f64], period: usize) -> Vec<f64> {
    sma(volume, period)
}

pub fn volume_ratio(volume: &[f64], period: usize, offset: usize) -> Vec<f64> {
    let n = volume.len();
    let mut out = vec![NAN; n];
    if period == 0 || offset == 0 || period + offset > n {
        return out;
    }
    for i in (period + offset - 1)..n {
        let base_index = i + 1 - offset;
        let end = i - offset;
        let start = end + 1 - period;
        let avg = volume[start..=end].iter().sum::<f64>() / period as f64;
        if avg > 0.0 {
            out[i] = volume[base_index] / avg;
        }
    }
    out
}

pub fn volume_spike(volume: &[f64], period: usize, threshold_ratio: f64) -> Vec<f64> {
    volume_ratio(volume, period, 1)
        .into_iter()
        .map(|value| {
            if value.is_nan() {
                NAN
            } else if value >= threshold_ratio {
                1.0
            } else {
                0.0
            }
        })
        .collect()
}

pub fn ema_distance_pct(values: &[f64], period: usize) -> Vec<f64> {
    let ema_values = ema(values, period);
    values
        .iter()
        .zip(ema_values.iter())
        .map(|(price, ema_value)| {
            if ema_value.is_nan() || *ema_value == 0.0 {
                NAN
            } else {
                ((*price - *ema_value) / *ema_value) * 100.0
            }
        })
        .collect()
}

pub fn ma_gap_pct(values: &[f64], fast_period: usize, slow_period: usize) -> Vec<f64> {
    let n = values.len();
    let fast = sma(values, fast_period);
    let slow = sma(values, slow_period);
    let mut out = vec![NAN; n];
    for i in 0..n {
        let fast_value = fast[i];
        let slow_value = slow[i];
        if fast_value.is_nan() || slow_value.is_nan() || slow_value == 0.0 {
            continue;
        }
        out[i] = ((fast_value - slow_value).abs() / slow_value.abs()) * 100.0;
    }
    out
}

pub fn ma_gap_change_pct(
    values: &[f64],
    fast_period: usize,
    slow_period: usize,
    lookback_bars: usize,
) -> Vec<f64> {
    let gap = ma_gap_pct(values, fast_period, slow_period);
    let n = gap.len();
    let mut out = vec![NAN; n];
    if lookback_bars == 0 {
        return out;
    }
    for i in lookback_bars..n {
        let current = gap[i];
        let previous = gap[i - lookback_bars];
        if current.is_nan() || previous.is_nan() {
            continue;
        }
        out[i] = current - previous;
    }
    out
}

pub fn sar(candles: &[Candle], af_start: f64, af_step: f64, af_max: f64) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if n < 2 {
        return out;
    }

    let mut rising = candles[1].close >= candles[0].close;
    let mut af = af_start.max(0.0001);
    let mut ep = if rising {
        candles[0].high.max(candles[1].high)
    } else {
        candles[0].low.min(candles[1].low)
    };
    let mut sar = if rising {
        candles[0].low
    } else {
        candles[0].high
    };

    out[1] = sar;

    for i in 2..n {
        sar = sar + af * (ep - sar);
        if rising {
            sar = sar.min(candles[i - 1].low).min(candles[i - 2].low);
            if candles[i].low < sar {
                rising = false;
                sar = ep;
                ep = candles[i].low;
                af = af_start.max(0.0001);
            } else if candles[i].high > ep {
                ep = candles[i].high;
                af = (af + af_step).min(af_max);
            }
        } else {
            sar = sar.max(candles[i - 1].high).max(candles[i - 2].high);
            if candles[i].high > sar {
                rising = true;
                sar = ep;
                ep = candles[i].high;
                af = af_start.max(0.0001);
            } else if candles[i].low < ep {
                ep = candles[i].low;
                af = (af + af_step).min(af_max);
            }
        }
        out[i] = sar;
    }

    out
}

pub fn range_compression(
    candles: &[Candle],
    window_bars: usize,
    baseline_window_bars: usize,
    offset_bars: usize,
) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if window_bars == 0 || baseline_window_bars == 0 || offset_bars == 0 {
        return out;
    }
    let required = window_bars + baseline_window_bars + offset_bars;
    if required > n {
        return out;
    }

    for i in (required - 1)..n {
        let current_end = i + 1 - offset_bars;
        let current_start = current_end - window_bars;
        let baseline_end = current_start;
        let baseline_start = baseline_end - baseline_window_bars;

        let recent_slice = &candles[current_start..current_end];
        let baseline_slice = &candles[baseline_start..baseline_end];

        let recent_high = recent_slice.iter().map(|c| c.high).fold(f64::MIN, f64::max);
        let recent_low = recent_slice.iter().map(|c| c.low).fold(f64::MAX, f64::min);
        let baseline_high = baseline_slice
            .iter()
            .map(|c| c.high)
            .fold(f64::MIN, f64::max);
        let baseline_low = baseline_slice
            .iter()
            .map(|c| c.low)
            .fold(f64::MAX, f64::min);

        let recent_range = recent_high - recent_low;
        let baseline_range = baseline_high - baseline_low;
        if baseline_range > 0.0 {
            out[i] = recent_range / baseline_range;
        }
    }

    out
}

fn directional_change_count(
    candles: &[Candle],
    lookback_bars: usize,
    offset_bars: usize,
    high: bool,
) -> Vec<f64> {
    let n = candles.len();
    let mut out = vec![NAN; n];
    if lookback_bars < 2 || offset_bars == 0 || lookback_bars + offset_bars > n {
        return out;
    }

    for i in (lookback_bars + offset_bars - 1)..n {
        let end = i + 1 - offset_bars;
        let start = end - lookback_bars;
        let window = &candles[start..end];
        let mut count = 0usize;
        for j in 1..window.len() {
            let changed = if high {
                window[j].high < window[j - 1].high
            } else {
                window[j].low > window[j - 1].low
            };
            if changed {
                count += 1;
            }
        }
        out[i] = count as f64;
    }

    out
}

pub fn lower_high_count(candles: &[Candle], lookback_bars: usize, offset_bars: usize) -> Vec<f64> {
    directional_change_count(candles, lookback_bars, offset_bars, true)
}

pub fn higher_low_count(candles: &[Candle], lookback_bars: usize, offset_bars: usize) -> Vec<f64> {
    directional_change_count(candles, lookback_bars, offset_bars, false)
}

fn shifted_rolling_extreme(values: &[f64], period: usize, offset: usize, high: bool) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![NAN; n];
    if period == 0 || period + offset > n {
        return out;
    }
    for i in (period + offset - 1)..n {
        let end = i - offset;
        let start = end + 1 - period;
        out[i] = values[start..=end].iter().cloned().fold(
            if high { f64::MIN } else { f64::MAX },
            if high { f64::max } else { f64::min },
        );
    }
    out
}

pub fn shifted_rolling_high(values: &[f64], period: usize, offset: usize) -> Vec<f64> {
    shifted_rolling_extreme(values, period, offset, true)
}

pub fn shifted_rolling_low(values: &[f64], period: usize, offset: usize) -> Vec<f64> {
    shifted_rolling_extreme(values, period, offset, false)
}

fn scale_rolling_level(refs: Vec<f64>, pct: f64) -> Vec<f64> {
    refs.into_iter()
        .map(|value| {
            if value.is_nan() {
                NAN
            } else {
                value * (1.0 + pct / 100.0)
            }
        })
        .collect()
}

pub fn high_pullback_level(
    high: &[f64],
    period: usize,
    offset: usize,
    pullback_pct: f64,
) -> Vec<f64> {
    scale_rolling_level(
        shifted_rolling_high(high, period, offset),
        -pullback_pct,
    )
}

pub fn low_rebound_level(low: &[f64], period: usize, offset: usize, rebound_pct: f64) -> Vec<f64> {
    scale_rolling_level(shifted_rolling_low(low, period, offset), rebound_pct)
}

/// Upside mirror of `high_pullback_level`: the rolling-high reference (the highest
/// `high` over `period` bars ending `offset` bars back) lifted by `breakout_pct`.
/// A close crossing above this line is a breakout `breakout_pct`% past the prior
/// high — the entry trigger for a momentum/surge breakout strategy.
pub fn high_breakout_level(
    high: &[f64],
    period: usize,
    offset: usize,
    breakout_pct: f64,
) -> Vec<f64> {
    scale_rolling_level(
        shifted_rolling_high(high, period, offset),
        breakout_pct,
    )
}

/// The single-series indicators (input is one `&[f64]`, not OHLC candles).
/// `None` for any other runtime indicator name. Shared by the candle-close path
/// in `dsl::resolve_series_with_context` and the `source` chaining path.
pub fn single_series_indicator(name: &str, params: &[f64], values: &[f64]) -> Option<Vec<f64>> {
    let p = |i: usize| params.get(i).copied().unwrap_or(0.0) as usize;
    let pf = |i: usize| params.get(i).copied().unwrap_or(0.0);
    Some(match name {
        "ma" | "sma" => sma(values, p(0)),
        "ema" => ema(values, p(0)),
        "alma" => alma(values, p(0), params.get(1).copied().unwrap_or(6.0), params.get(2).copied().unwrap_or(0.85)),
        "dema" => dema(values, p(0)),
        "tema" => tema(values, p(0)),
        "t3" => t3(values, p(0), params.get(1).copied().unwrap_or(0.7)),
        "hma" => hma(values, p(0)),
        "lwma" => lwma(values, p(0)),
        "trima" => trima(values, p(0)),
        "wma" => wma(values, p(0)),
        "kama" => kama(values, p(0)),
        "vidya" => vidya(values, p(0)),
        "zlema" => zlema(values, p(0)),
        "rsi" => rsi(values, p(0)),
        "roc" | "returns" => roc(values, p(0)),
        "momentum" => momentum(values, p(0)),
        "bb_upper" => bbands(values, p(0), pf(1)).upper,
        "bb_middle" => bbands(values, p(0), pf(1)).middle,
        "bb_lower" => bbands(values, p(0), pf(1)).lower,
        "bb_percent_b" => bb_percent_b(values, p(0), pf(1)),
        "bb_bandwidth" => bb_bandwidth(values, p(0), pf(1)),
        "std" => stddev(values, p(0)),
        "variance" => variance(values, p(0)),
        _ => return None,
    })
}

/// Runs a single-series indicator over a parent series that has leading NaN
/// warm-up (an indicator-of-indicator input). The calculation starts at the first
/// finite parent value, so e.g. `EMA(RSI(14), 9)` seeds on the 9th finite RSI,
/// exactly like feeding LEAN's child indicator only once the parent is ready.
/// `start == 0` is identical to `single_series_indicator`.
pub fn compute_on_finite_tail(name: &str, params: &[f64], values: &[f64]) -> Option<Vec<f64>> {
    let start = values.iter().position(|value| value.is_finite()).unwrap_or(values.len());
    if start == 0 {
        return single_series_indicator(name, params, values);
    }
    let tail = single_series_indicator(name, params, &values[start..])?;
    let mut out = vec![f64::NAN; values.len()];
    out[start..].copy_from_slice(&tail);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicator_context::{IndicatorEvalContext, MarketTimezone};

    const DAY_SECS: i64 = 86_400;
    const BASE_TS: i64 = 1_767_225_600; // 2026-01-01 00:00:00 UTC

    fn daily_candles(count: usize) -> Vec<Candle> {
        (0..count)
            .map(|i| {
                let close = 100.0 + ((i as f64) * 0.7).sin() * 10.0 + i as f64 * 0.05;
                Candle::new(
                    BASE_TS + i as i64 * DAY_SECS,
                    close,
                    close + 1.0,
                    close - 1.0,
                    close,
                    1_000.0,
                )
            })
            .collect()
    }

    fn intraday_day(day_offset: i64, bars_per_day: usize) -> Vec<Candle> {
        let day_base = BASE_TS + day_offset * DAY_SECS;
        (0..bars_per_day)
            .map(|i| {
                let ts = day_base + i as i64 * 300;
                let close = 100.0 + day_offset as f64 * 10.0 + i as f64;
                Candle::new(ts, close, close + 0.5, close - 0.5, close, 10.0)
            })
            .collect()
    }

    #[test]
    fn higher_tf_ema_and_rsi_regime_compute_on_daily_series() {
        let candles = daily_candles(125);
        let ema_series = higher_tf_ema_with(&candles, 5, 5, None);
        assert_eq!(ema_series.len(), candles.len());
        assert!(ema_series[..24].iter().all(|value| value.is_nan()));
        let finite: Vec<f64> = ema_series[24..].to_vec();
        assert_eq!(finite.len(), 101);
        assert!(finite.iter().all(|value| value.is_finite()));
        let min_close = candles.iter().map(|c| c.close).fold(f64::INFINITY, f64::min);
        let max_close = candles.iter().map(|c| c.close).fold(f64::NEG_INFINITY, f64::max);
        assert!(
            finite.iter().all(|value| (min_close..=max_close).contains(value)),
            "higher_tf_ema must stay within the close range"
        );

        let ctx = IndicatorEvalContext::new(MarketTimezone::Kr, "1d");
        let ema_with_ctx = higher_tf_ema_with(&candles, 5, 5, Some(&ctx));
        assert_eq!(
            ema_with_ctx.iter().filter(|value| value.is_finite()).count(),
            101
        );
        assert!(ema_with_ctx[24..].iter().all(|value| value.is_finite()));

        for bull in [true, false] {
            let series = higher_tf_rsi_regime_with(&candles, 5, 5, 3, 55.0, bull, None);
            let values: Vec<f64> =
                series.iter().copied().filter(|value| value.is_finite()).collect();
            assert!(!values.is_empty(), "bull={bull} must produce finite regime values");
            assert!(values.iter().all(|value| *value == 0.0 || *value == 1.0));
            let with_ctx =
                higher_tf_rsi_regime_with(&candles, 5, 5, 3, 55.0, bull, Some(&ctx));
            let ctx_values: Vec<f64> = with_ctx
                .iter()
                .copied()
                .filter(|value| value.is_finite())
                .collect();
            assert!(!ctx_values.is_empty());
            assert!(ctx_values.iter().all(|value| *value == 0.0 || *value == 1.0));
        }
    }

    #[test]
    fn higher_tf_grouped_closes_keeps_session_reset_for_intraday_series() {
        let mut four_bars_per_day = intraday_day(0, 4);
        four_bars_per_day.extend(intraday_day(1, 4));
        let (higher, mapping) = higher_tf_grouped_closes(&four_bars_per_day, 5);
        assert!(
            higher.is_empty(),
            "4 intraday bars per session must never complete a 5-bar bucket"
        );
        assert!(mapping.iter().all(Option::is_none));
        let ema = higher_tf_ema_with(&four_bars_per_day, 5, 2, None);
        assert!(ema.iter().all(|value| value.is_nan()));

        let mut six_bars_per_day = intraday_day(0, 6);
        six_bars_per_day.extend(intraday_day(1, 6));
        let (higher, mapping) = higher_tf_grouped_closes(&six_bars_per_day, 5);
        assert_eq!(higher.len(), 2);
        assert_eq!(higher[0], six_bars_per_day[4].close, "first bucket closes on day 1 bar 5");
        assert_eq!(
            higher[1], six_bars_per_day[10].close,
            "second bucket starts fresh at day 2 first bar and closes on day 2 bar 5"
        );
        assert!(mapping[..4].iter().all(Option::is_none));
        assert!(mapping[4..10].iter().all(|mapped| *mapped == Some(0)));
        assert!(mapping[10..12].iter().all(|mapped| *mapped == Some(1)));
    }
}
