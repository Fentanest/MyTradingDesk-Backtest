//! Moving averages ported from LEAN 17744 (a2537513), Indicators/*.cs.
//! Expose only IsReady values; intermediate LEAN warmup values stay internal.

use super::{ema, Candle};

/// ArnaudLegouxMovingAverage.cs:50-64,112-117. Python maps sigma through int().
pub fn alma(values: &[f64], period: usize, sigma: f64, offset: f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    let sigma = sigma.trunc();
    if period == 0
        || period > values.len()
        || !sigma.is_finite()
        || sigma == 0.0
        || !(0.0..=1.0).contains(&offset)
    {
        return out;
    }
    // LEAN floors a decimal product: e.g. 0.58 * 50 is 29, whereas a
    // binary-float product is just below 29. Preserve the decimal parameter
    // at this discontinuity without introducing a decimal indicator framework.
    let offset_text = offset.to_string();
    let m = if let Some((_, digits)) = offset_text.split_once('.') {
        let numerator = digits.parse::<u128>().expect("bounded decimal offset");
        // More than 38 fractional places implies a tiny f64 offset; even
        // usize::MAX samples cannot make its product reach one.
        10_u128
            .checked_pow(digits.len() as u32)
            .map_or(0.0, |scale| {
                (numerator * (period - 1) as u128 / scale) as f64
            })
    } else {
        offset * (period - 1) as f64
    };
    let s = period as f64 / sigma;
    let weights: Vec<_> = (0..period)
        .map(|i| (-((i as f64 - m).powi(2)) / (2.0 * s * s)).exp())
        .collect();
    let sum: f64 = weights.iter().sum();
    for (i, window) in values.windows(period).enumerate() {
        out[i + period - 1] = window
            .iter()
            .zip(&weights)
            .rev()
            .map(|(v, w)| v * (w / sum))
            .sum();
    }
    out
}

// DoubleExponentialMovingAverage.cs:61-82. EMA2 receives only ready EMA1.
fn generalized_dema(values: &[f64], period: usize, factor: f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() || !factor.is_finite() {
        return out;
    }
    let first = ema(values, period);
    let second = ema(&first[period - 1..], period);
    for (i, value) in second.into_iter().enumerate() {
        out[i + period - 1] = (factor + 1.0) * first[i + period - 1] - factor * value;
    }
    out
}

pub fn dema(values: &[f64], period: usize) -> Vec<f64> {
    generalized_dema(values, period, 1.0)
}

/// TripleExponentialMovingAverage.cs:59-81. Each EMA starts when its parent is ready.
pub fn tema(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() {
        return out;
    }
    let first = ema(values, period);
    let second = ema(&first[period - 1..], period);
    if period > second.len() {
        return out;
    }
    let third = ema(&second[period - 1..], period);
    for (i, value) in third.into_iter().enumerate() {
        let j = i + 2 * (period - 1);
        out[j] = 3.0 * first[j] - 3.0 * second[i + period - 1] + value;
    }
    out
}

/// T3MovingAverage.cs:61-87: three generalized DEMAs, gated in order.
pub fn t3(values: &[f64], period: usize, factor: f64) -> Vec<f64> {
    let mut out = generalized_dema(values, period, factor);
    if period == 0 || period > values.len() {
        return out;
    }
    let delay = 2 * (period - 1);
    for stage in 1..=2 {
        let start = stage * delay;
        if start >= values.len() {
            return vec![f64::NAN; values.len()];
        }
        let next = generalized_dema(&out[start..], period, factor);
        out[..start].fill(f64::NAN);
        out[start..].copy_from_slice(&next);
    }
    out
}

/// LinearWeightedMovingAverage.cs:68-87 (distinct from Wilder's `wma`).
pub fn lwma(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() {
        return out;
    }
    let denominator = period as f64 * (period as f64 + 1.0) / 2.0;
    for (i, window) in values.windows(period).enumerate() {
        out[i + period - 1] = window
            .iter()
            .enumerate()
            .rev()
            .map(|(j, v)| (j + 1) as f64 * v)
            .sum::<f64>()
            / denominator;
    }
    out
}

/// HullMovingAverage.cs:35-43,82-90. Math.Round uses ties-to-even, not floor.
pub fn hma(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period < 2 || period > values.len() {
        return out;
    }
    let fast = lwma(values, (period as f64 / 2.0).round_ties_even() as usize);
    let slow = lwma(values, period);
    let difference: Vec<_> = fast[period - 1..]
        .iter()
        .zip(&slow[period - 1..])
        .map(|(f, s)| 2.0 * f - s)
        .collect();
    let hull = lwma(
        &difference,
        (period as f64).sqrt().round_ties_even() as usize,
    );
    out[period - 1..].copy_from_slice(&hull);
    out
}

/// TriangularMovingAverage.cs:40-44,71-76: both SMAs update on every sample.
pub fn trima(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() {
        return out;
    }
    let p1 = period.div_ceil(2);
    let p2 = period / 2 + 1;
    let mut first = Vec::with_capacity(values.len());
    let (mut sum1, mut sum2) = (0.0, 0.0);
    for (i, &value) in values.iter().enumerate() {
        sum1 += value;
        if i >= p1 {
            sum1 -= values[i - p1];
        }
        first.push(sum1 / (i + 1).min(p1) as f64);
        sum2 += first[i];
        if i >= p2 {
            sum2 -= first[i - p2];
        }
        if i + 1 >= period {
            out[i] = sum2 / (i + 1).min(p2) as f64;
        }
    }
    out
}

/// WilderMovingAverage.cs:74-81: SMA before readiness, recursion at period.
pub fn wma(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() {
        return out;
    }
    let k = 1.0 / period as f64;
    let mut current = 0.0;
    let mut sum = 0.0;
    for (i, &value) in values.iter().enumerate() {
        if i + 1 < period {
            sum += value;
            current = sum / (i + 1) as f64;
        } else {
            current = value * k + current * (1.0 - k);
            out[i] = current;
        }
    }
    out
}

/// KaufmanAdaptiveMovingAverage.cs:62-87; KaufmanEfficiencyRatio.cs:41-93.
/// The inherited window Period is the requested period + 1. Defaults: 2, 30.
pub fn kama(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period >= values.len() {
        return out;
    }
    let slow = 2.0 / 31.0;
    let diff = 2.0 / 3.0 - slow;
    let (mut sum_roc, mut previous, mut trailing) = (0.0, 0.0, 0.0);
    for i in 1..values.len() {
        if i <= period {
            sum_roc += (values[i] - values[i - 1]).abs();
        }
        if i < period {
            continue;
        }
        let new_trailing = values[i - period];
        let period_roc = values[i] - new_trailing;
        if i > period {
            sum_roc -= (trailing - new_trailing).abs();
            sum_roc += (values[i] - values[i - 1]).abs();
        } else {
            previous = values[i - 1];
        }
        trailing = new_trailing;
        let ratio = if sum_roc <= period_roc || sum_roc == 0.0 {
            1.0
        } else {
            (period_roc / sum_roc).abs()
        };
        let smoothing = (ratio * diff + slow).powi(2);
        previous += (values[i] - previous) * smoothing;
        out[i] = previous;
    }
    out
}

/// VariableIndexDynamicAverage.cs:60-84; ChandeMomentumOscillator.cs:66-96.
/// LEAN's CMO uses Wilder-smoothed gains/losses after its initial period.
pub fn vidya(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period >= values.len() {
        return out;
    }
    let smoothing = 2.0 / (period as f64 + 1.0);
    let (mut gain, mut loss, mut current) = (0.0, 0.0, values[0]);
    for i in 1..values.len() {
        let difference = values[i] - values[i - 1];
        if i > period {
            gain *= (period - 1) as f64;
            loss *= (period - 1) as f64;
        }
        if difference < 0.0 {
            loss -= difference;
        } else {
            gain += difference;
        }
        if i < period {
            current = values[i];
            continue;
        }
        gain /= period as f64;
        loss /= period as f64;
        let sum = gain + loss;
        let cmo = if sum != 0.0 {
            (100.0 * ((gain - loss) / sum) / 100.0).abs()
        } else {
            0.0
        };
        current = values[i] * smoothing * cmo + current * (1.0 - smoothing * cmo);
        out[i] = current;
    }
    out
}

/// FractalAdaptiveMovingAverage.cs:38-67,76-128. Default longPeriod is 198.
pub fn frama(candles: &[Candle], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if period == 0 || !period.is_multiple_of(2) || period > candles.len() {
        return out;
    }
    let w = (2.0_f64 / 199.0).ln();
    let range = |rows: &[Candle]| {
        let high = rows
            .iter()
            .map(|c| c.high)
            .fold(f64::NEG_INFINITY, f64::max);
        let low = rows.iter().map(|c| c.low).fold(f64::INFINITY, f64::min);
        (high - low) / rows.len() as f64
    };
    let mut current = (candles[period - 1].high + candles[period - 1].low) / 2.0;
    out[period - 1] = current;
    for i in period..candles.len() {
        let window = &candles[i + 1 - period..=i];
        let n1 = range(&window[period / 2..]);
        let n2 = range(&window[..period / 2]);
        let n3 = range(window);
        let dimension = if n1 + n2 > 0.0 && n3 > 0.0 {
            ((n1 + n2) / n3).ln() / 2.0_f64.ln()
        } else {
            0.0
        };
        let alpha = (w * (dimension - 1.0)).exp().clamp(0.01, 1.0);
        let price = (candles[i].high + candles[i].low) / 2.0;
        current = alpha * price + (1.0 - alpha) * current;
        out[i] = current;
    }
    out
}

/// ZeroLagExponentialMovingAverage.cs:37-54,82-89; Delay.cs:45-66.
/// IsReady depends on the actual rounded delay, which can differ from WarmUpPeriod.
pub fn zlema(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period == 0 || period > values.len() {
        return out;
    }
    let lag = ((period - 1) as f64 / 2.0).round_ties_even() as usize;
    // Delay(0) is rejected by LEAN's WindowIndicator constructor.
    if lag == 0 {
        return out;
    }
    let adjusted: Vec<_> = (lag..values.len())
        .map(|i| values[i] + (values[i] - values[i - lag]))
        .collect();
    out[lag..].copy_from_slice(&ema(&adjusted, period));
    out
}
