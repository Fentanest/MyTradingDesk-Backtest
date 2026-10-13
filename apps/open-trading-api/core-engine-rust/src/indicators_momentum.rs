//! Momentum/oscillators from LEAN 17744 (a2537513), Indicators/*.cs.
//! Internal child updates follow LEAN; only IsReady values leave this module.

use super::{ema, lwma, sma, Candle};

/// AwesomeOscillator.cs:44-88: Simple MAs of (H+L)/2, both ready.
pub fn ao(candles: &[Candle], fast: usize, slow: usize) -> Vec<f64> {
    let median: Vec<_> = candles.iter().map(|c| (c.high + c.low) / 2.0).collect();
    sma(&median, fast).iter().zip(sma(&median, slow)).map(|(f, s)| f - s).collect()
}

/// BalanceOfPower.cs:47-62: ready on the first bar, zero for nonpositive range.
pub fn bop(candles: &[Candle]) -> Vec<f64> {
    candles.iter().map(|c| {
        if c.high > c.low { (c.close - c.open) / (c.high - c.low) } else { 0.0 }
    }).collect()
}

/// ChandeMomentumOscillator.cs:53-96: initial sum, then Wilder recursion.
pub fn cmo(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period >= values.len() { return out; }
    let (mut gain, mut loss) = (0.0, 0.0);
    for i in 1..values.len() {
        if i > period {
            gain *= (period - 1) as f64;
            loss *= (period - 1) as f64;
        }
        let difference = values[i] - values[i - 1];
        if difference < 0.0 { loss -= difference; } else { gain += difference; }
        if i >= period {
            gain /= period as f64;
            loss /= period as f64;
            let sum = gain + loss;
            out[i] = if sum != 0.0 { 100.0 * ((gain - loss) / sum) } else { 0.0 };
        }
    }
    out
}

// RateOfChange.cs:64-71 + RateOfChangePercent.cs:51. Do not use the existing
// ROC's near-zero cutoff: LEAN only special-cases an exactly zero denominator.
fn roc_percent(value: f64, previous: f64) -> f64 {
    if previous == 0.0 { 0.0 } else { 100.0 * ((value - previous) / previous) }
}

/// CoppockCurve.cs:70-77,96-105: both percent ROCs feed LWMA on readiness.
pub fn coppock(values: &[f64], short: usize, long: usize, weighted: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    let start = short.max(long);
    if short == 0 || long == 0 || weighted == 0 || start >= values.len() { return out; }
    let sum: Vec<_> = (start..values.len()).map(|i| {
        roc_percent(values[i], values[i - short]) + roc_percent(values[i], values[i - long])
    }).collect();
    out[start..].copy_from_slice(&lwma(&sum, weighted));
    out
}

/// DetrendedPriceOscillator.cs:34-52,81-85; Delay.cs:45-66.
/// Actual readiness is max(period, floor(period/2)+2), unlike WarmUpPeriod.
pub fn dpo(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() { return out; }
    let lag = period / 2 + 1;
    let average = sma(values, period);
    for i in lag.max(period - 1)..values.len() { out[i] = values[i - lag] - average[i]; }
    out
}

/// FisherTransform.cs:89-109,139-150: median extrema, unclipped recursive x.
pub fn fisher(candles: &[Candle], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if period == 0 || period > candles.len() { return out; }
    let median: Vec<_> = candles.iter().map(|c| (c.low + c.high) / 2.0).collect();
    let (mut previous, mut current) = (0.0, 0.0);
    for (i, window) in median.windows(period).enumerate() {
        let low = window.iter().copied().fold(f64::INFINITY, f64::min);
        let high = window.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let (mut x, mut y) = (0.0, 0.0);
        if low != high {
            x = 0.33 * 2.0 * ((median[i + period - 1] - low) / (high - low) - 0.5)
                + (1.0 - 0.33) * previous;
            let clipped = x.clamp(-0.999, 0.999);
            y = 0.5 * ((1.0 + clipped) / (1.0 - clipped)).ln();
        }
        previous = x;
        current = y + 0.5 * current;
        out[i + period - 1] = current;
    }
    out
}

/// LogReturn.cs:30,58-71; WindowIndicator.cs:53. First ready value uses
/// the oldest retained value; subsequent ones use MostRecentlyRemoved.
pub fn logr(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() { return out; }
    for i in period - 1..values.len() {
        let previous = values[i.saturating_sub(period)];
        let ratio = if previous == 0.0 { 0.0 } else { values[i] / previous };
        let result = ratio.ln();
        // LEAN converts +/- infinity to zero; negative ratios remain invalid.
        out[i] = if result.is_infinite() { 0.0 } else { result };
    }
    out
}

/// Trix.cs:58-86: three gated EMAs followed by a 1-period percent ROC.
pub fn trix(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() { return out; }
    let first = ema(values, period);
    let second = ema(&first[period - 1..], period);
    if period > second.len() { return out; }
    let third = ema(&second[period - 1..], period);
    for i in period..third.len() {
        out[i + 2 * (period - 1)] = roc_percent(third[i], third[i - 1]);
    }
    out
}

/// MassIndex.cs:42-45,61,86-98; IndicatorExtensions.cs:50-59,290-293.
/// EMA2 receives ready EMA1 during its Updated event, before the ratio sum.
pub fn mass_index(candles: &[Candle], period: usize, sum_period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if period == 0 || period > candles.len() || sum_period == 0 { return out; }
    let ranges: Vec<_> = candles.iter().map(|c| c.high - c.low).collect();
    let first = ema(&ranges, period);
    let second = ema(&first[period - 1..], period);
    if period > second.len() { return out; }
    let start = 2 * (period - 1);
    let ratios: Vec<_> = second[period - 1..].iter().enumerate().map(|(i, &denominator)| {
        if denominator == 0.0 { 0.0 } else { first[i + start] / denominator }
    }).collect();
    if sum_period > ratios.len() { return out; }
    let mut sum = 0.0;
    for (i, &ratio) in ratios.iter().enumerate() {
        sum += ratio;
        if i >= sum_period { sum -= ratios[i - sum_period]; }
        if i + 1 >= sum_period { out[start + i] = sum; }
    }
    out
}

/// ChoppinessIndex.cs:38-61,78-119; TrueRange.cs:64-84.
pub fn chop(candles: &[Candle], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if period == 0 || period > candles.len() { return out; }
    let ranges: Vec<_> = candles.iter().enumerate().map(|(i, c)| {
        let range = c.high - c.low;
        if i == 0 { range } else {
            range.max((candles[i - 1].close - c.high).abs())
                .max((candles[i - 1].close - c.low).abs())
        }
    }).collect();
    for (i, window) in candles.windows(period).enumerate() {
        let high = window.iter().map(|c| c.high).fold(f64::NEG_INFINITY, f64::max);
        let low = window.iter().map(|c| c.low).fold(f64::INFINITY, f64::min);
        out[i + period - 1] = if high == low { 100.0 } else {
            let sum: f64 = ranges[i..i + period].iter().rev().sum();
            100.0 * (sum / (high - low)).log10() / (period as f64).log10()
        };
    }
    out
}
