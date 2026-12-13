//! Volume/volatility indicators from LEAN 17744 (a2537513), Indicators/*.cs.
//! Python supplies TradeBar OHLCV; public outputs are gated by parent IsReady.
use super::{ema, sma, wma, Candle};

/// AccumulationDistribution.cs:47-62 (ad and adl are the same class).
pub fn ad(candles: &[Candle]) -> Vec<f64> {
    let mut total = 0.0;
    candles
        .iter()
        .map(|bar| {
            if bar.high > bar.low {
                total += ((bar.close - bar.low) - (bar.high - bar.close)) / (bar.high - bar.low)
                    * bar.volume;
            }
            total
        })
        .collect()
}

/// AccumulationDistributionOscillator.cs:49-79; both EMAs consume every AD.
pub fn cho(candles: &[Candle], fast: usize, slow: usize) -> Vec<f64> {
    let values = ad(candles);
    ema(&values, fast)
        .iter()
        .zip(ema(&values, slow))
        .map(|(f, s)| f - s)
        .collect()
}

/// ChaikinMoneyFlow.cs:69-101. Zero range contributes zero; volume still counts.
pub fn cmf(candles: &[Candle], period: usize) -> Vec<f64> {
    let flow: Vec<_> = candles
        .iter()
        .map(|b| {
            if b.high > b.low {
                b.volume * (b.close - b.low - (b.high - b.close)) / (b.high - b.low)
            } else {
                0.0
            }
        })
        .collect();
    let volume: Vec<_> = candles.iter().map(|b| b.volume).collect();
    sma(&flow, period)
        .iter()
        .zip(sma(&volume, period))
        .map(|(f, v)| if v == 0.0 { 0.0 } else { f / v })
        .collect()
}

/// ForceIndex.cs:52-88: skip the first bar, EMA of close delta * current volume.
pub fn force(candles: &[Candle], period: usize) -> Vec<f64> {
    if candles.is_empty() {
        return Vec::new();
    }
    let values: Vec<_> = candles
        .windows(2)
        .map(|b| (b[1].close - b[0].close) * b[1].volume)
        .collect();
    let mut out = vec![f64::NAN];
    out.extend(ema(&values, period));
    out
}

/// MoneyFlowIndex.cs:86-114. PreviousTypicalPrice starts at zero, including bar 1.
pub fn mfi(candles: &[Candle], period: usize) -> Vec<f64> {
    let mut previous = 0.0;
    let (mut positive, mut negative) = (Vec::new(), Vec::new());
    for b in candles {
        let typical = (b.high + b.low + b.close) / 3.0;
        positive.push(if typical > previous {
            typical * b.volume
        } else {
            0.0
        });
        negative.push(if typical < previous {
            typical * b.volume
        } else {
            0.0
        });
        previous = typical;
    }
    sma(&positive, period)
        .iter()
        .zip(sma(&negative, period))
        .map(|(p, n)| {
            if p + n == 0.0 {
                100.0
            } else {
                100.0 * p / (p + n)
            }
        })
        .collect()
}

/// KlingerVolumeOscillator.cs:64-157. Signal consumes zeros until both EMAs ready.
pub fn kvo(
    candles: &[Candle],
    fast: usize,
    slow: usize,
    signal: usize,
    select_signal: bool,
) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if fast == 0 || slow == 0 || signal == 0 || candles.len() < 3 {
        return out;
    }
    let (mut movement, mut previous_trend) = (0.0_f64, 0);
    let mut forces = Vec::new();
    for i in 1..candles.len() {
        let (b, previous) = (&candles[i], &candles[i - 1]);
        let trend = if b.high + b.low + b.close > previous.high + previous.low + previous.close {
            1
        } else {
            -1
        };
        if i >= 2 {
            let range = b.high - b.low;
            if movement == 0.0 || trend != previous_trend {
                movement = range + previous.high - previous.low;
            } else {
                movement += range;
            }
            let denominator = if movement.abs() < 1e-8 {
                1e-8
            } else {
                movement
            };
            forces
                .push(b.volume * (2.0 * (range / denominator - 1.0)).abs() * trend as f64 * 100.0);
        }
        previous_trend = trend;
    }
    let line: Vec<_> = ema(&forces, fast)
        .iter()
        .zip(ema(&forces, slow))
        .map(|(f, s)| if f.is_nan() || s.is_nan() { 0.0 } else { f - s })
        .collect();
    let selected = if select_signal {
        ema(&line, signal)
    } else {
        line
    };
    let start = (fast.max(slow).max(signal) - 1).min(selected.len());
    out[start + 2..].copy_from_slice(&selected[start..]);
    out
}

// TrueRange.cs:64-85: first bar uses high-low, unlike ADX's first zero TR.
fn true_ranges(candles: &[Candle]) -> Vec<f64> {
    candles
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let range = b.high - b.low;
            if i == 0 {
                range
            } else {
                range
                    .max((b.high - candles[i - 1].close).abs())
                    .max((b.low - candles[i - 1].close).abs())
            }
        })
        .collect()
}

/// NormalizedAverageTrueRange.cs:37-91: SMA through period+1, then Wilder recursion.
pub fn natr(candles: &[Candle], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if period == 0 || period >= candles.len() {
        return out;
    }
    let tr = true_ranges(candles);
    let mut atr = tr[1..=period].iter().sum::<f64>() / period as f64;
    for i in period..candles.len() {
        if i > period {
            atr = (atr * (period - 1) as f64 + tr[i]) / period as f64;
        }
        out[i] = if candles[i].close == 0.0 {
            0.0
        } else {
            atr / candles[i].close * 100.0
        };
    }
    out
}

/// SuperTrend.cs:78-133: ATR.Update returns readiness; bands start on that bar.
pub fn supertrend(candles: &[Candle], period: usize, multiplier: f64) -> Vec<f64> {
    supertrend_components(candles, period, multiplier).0
}

/// SuperTrend direction: +1.0 while the line is the lower band (uptrend), -1.0 on the upper band.
pub fn supertrend_direction(candles: &[Candle], period: usize, multiplier: f64) -> Vec<f64> {
    supertrend_components(candles, period, multiplier).1
}

/// (value, direction) from one pass of the SuperTrend loop.
pub fn supertrend_components(
    candles: &[Candle],
    period: usize,
    multiplier: f64,
) -> (Vec<f64>, Vec<f64>) {
    let mut out = vec![f64::NAN; candles.len()];
    let mut dir = vec![f64::NAN; candles.len()];
    if period == 0 || period > candles.len() || !multiplier.is_finite() {
        return (out, dir);
    }
    let atr = wma(&true_ranges(candles), period);
    let (mut upper, mut lower, mut previous_super, mut value) = (0.0, 0.0, -1.0, 0.0);
    for i in period - 1..candles.len() {
        let b = &candles[i];
        let previous_close = if i == 0 { 0.0 } else { candles[i - 1].close };
        let basic_lower = (b.high + b.low) / 2.0 - multiplier * atr[i];
        let basic_upper = (b.high + b.low) / 2.0 + multiplier * atr[i];
        let next_lower = if basic_lower > lower || previous_close < lower {
            basic_lower
        } else {
            lower
        };
        let next_upper = if basic_upper < upper || previous_close > upper {
            basic_upper
        } else {
            upper
        };
        if previous_super == -1.0 || previous_super == upper {
            value = if b.close <= next_upper {
                next_upper
            } else {
                next_lower
            };
        } else if previous_super == lower {
            value = if b.close >= next_lower {
                next_lower
            } else {
                next_upper
            };
        }
        out[i] = value;
        dir[i] = if value == next_lower { 1.0 } else { -1.0 };
        (previous_super, upper, lower) = (value, next_upper, next_lower);
    }
    (out, dir)
}

/// AverageDirectionalIndex.cs:138-168,176-243. Equal positive moves belong to +DM.
/// Zero DI sum returns 50 without updating the Wilder average or its readiness.
pub fn adx_output(
    high: &[f64],
    low: &[f64],
    close: &[f64],
    period: usize,
    output: &str,
) -> Vec<f64> {
    let mut out = vec![f64::NAN; close.len()];
    if period == 0 || high.len() != close.len() || low.len() != close.len() {
        return out;
    }
    let (mut tr_sum, mut plus_sum, mut minus_sum) = (0.0, 0.0, 0.0);
    let (mut dx_count, mut dx_sum, mut average) = (0, 0.0, 0.0);
    for i in 1..close.len() {
        let up = high[i] - high[i - 1];
        let down = low[i - 1] - low[i];
        let tr = (high[i] - low[i])
            .max((high[i] - close[i - 1]).abs())
            .max((low[i] - close[i - 1]).abs());
        let plus = if up > 0.0 && up >= down { up } else { 0.0 };
        let minus = if down > 0.0 && down > up { down } else { 0.0 };
        // LEAN Samples = i+1; decay starts only after period+1 samples.
        let decay = if i > period { 1.0 / period as f64 } else { 0.0 };
        tr_sum = tr_sum + tr - tr_sum * decay;
        plus_sum = plus_sum + plus - plus_sum * decay;
        minus_sum = minus_sum + minus - minus_sum * decay;
        let pdi = if i >= period && tr_sum != 0.0 {
            100.0 * plus_sum / tr_sum
        } else {
            0.0
        };
        let mdi = if i >= period && tr_sum != 0.0 {
            100.0 * minus_sum / tr_sum
        } else {
            0.0
        };
        let value = if pdi + mdi == 0.0 {
            50.0
        } else {
            let dx = 100.0 * (pdi - mdi).abs() / (pdi + mdi);
            dx_count += 1;
            if dx_count < period {
                dx_sum += dx;
                average = dx_sum / dx_count as f64;
            } else {
                average = dx / period as f64 + average * (1.0 - 1.0 / period as f64);
            }
            average
        };
        if dx_count >= period {
            out[i] = match output {
                "adx_plus_di" => pdi,
                "adx_minus_di" => mdi,
                _ => value,
            };
        }
    }
    out
}

/// AverageDirectionalMovementIndexRating.cs:35-81: history contains only ready ADX.
pub fn adxr(candles: &[Candle], period: usize) -> Vec<f64> {
    let (high, low, close): (Vec<_>, Vec<_>, Vec<_>) = (
        candles.iter().map(|b| b.high).collect(),
        candles.iter().map(|b| b.low).collect(),
        candles.iter().map(|b| b.close).collect(),
    );
    let values = adx_output(&high, &low, &close, period, "adx");
    let mut history = Vec::new();
    values
        .into_iter()
        .map(|value| {
            if value.is_nan() {
                return f64::NAN;
            }
            history.push(value);
            if history.len() >= period {
                (value + history[history.len() - period]) / 2.0
            } else {
                f64::NAN
            }
        })
        .collect()
}
