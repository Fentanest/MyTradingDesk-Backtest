//! Output-selectable indicators, LEAN 17744 (a2537513). Parent IsReady gates
//! every public output; child warmup values remain available internally.
use super::{ema, Candle};

// SimpleMovingAverage.cs: partial windows divide by Count, not Period.
fn partial_sma(values: &[f64], period: usize) -> Vec<f64> {
    let mut sum = 0.0;
    values.iter().enumerate().map(|(i, value)| {
        sum += value;
        if i >= period { sum -= values[i - period]; }
        sum / (i + 1).min(period) as f64
    }).collect()
}

// EMA.Current is zero before readiness (ExponentialMovingAverage.cs:116-127).
fn ema_current(values: &[f64], period: usize) -> Vec<f64> {
    ema(values, period).into_iter().map(|v| if v.is_nan() { 0.0 } else { v }).collect()
}

/// KnowSureThing.cs:100-181. Preserve Python's positional constructor call:
/// (roc1, roc2, roc3, roc4, 10, 13, 15, 20, 9), NOT four consecutive ROC periods.
pub fn kst(values: &[f64], params: [usize; 4], signal: bool) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if params.contains(&0) { return out; }
    let pairs = [(params[0], params[1]), (params[2], params[3]), (10, 13), (15, 20)];
    let ready = pairs.iter().map(|(r, m)| r + m).max().unwrap().max(9);
    let mut line = vec![0.0; values.len()];
    for (weight, (roc, ma)) in pairs.into_iter().enumerate() {
        if roc >= values.len() { continue; }
        let changes: Vec<_> = (roc..values.len()).map(|i| {
            if values[i - roc] == 0.0 { 0.0 }
            else { 100.0 * (values[i] - values[i - roc]) / values[i - roc] }
        }).collect();
        for (i, value) in partial_sma(&changes, ma).into_iter().enumerate() {
            line[i + roc] += (weight + 1) as f64 * value;
        }
    }
    let selected = if signal { partial_sma(&line, 9) } else { line };
    let start = (ready - 1).min(values.len());
    out[start..].copy_from_slice(&selected[start..]);
    out
}

/// PercentagePriceOscillator.cs:55-57, AbsolutePriceOscillator.cs:36,
/// MACD.cs:99-112: Signal/Histogram are unscaled MACD, signal period = slow.
pub fn ppo(values: &[f64], fast: usize, slow: usize, output: &str) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if fast == 0 || fast >= slow || slow > values.len() { return out; }
    let f = ema_current(values, fast);
    let s = ema_current(values, slow);
    let line: Vec<_> = f.iter().zip(&s).map(|(f, s)| f - s).collect();
    let signal = ema(&line[slow - 1..], slow);
    for i in 2 * slow - 2..values.len() {
        out[i] = match output {
            "ppo_signal" => signal[i + 1 - slow],
            "ppo_hist" => line[i] - signal[i + 1 - slow],
            _ => if s[i] != 0.0 { 100.0 * line[i] / s[i] } else { 0.0 },
        };
    }
    out
}

// Schaff's MAX/MIN(..., false) consume every update, including warmup zeros.
fn schaff_stoch(values: &[f64], period: usize) -> Vec<f64> {
    values.iter().enumerate().map(|(i, value)| {
        let window = &values[(i + 1).saturating_sub(period)..=i];
        let low = window.iter().copied().fold(f64::INFINITY, f64::min);
        let high = window.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if high > low { (value - low) / (high - low) * 100.0 } else { 0.0 }
    }).collect()
}

/// SchaffTrendCycle.cs:75-110. Readiness is MACD.Signal, not the double stochastic.
pub fn schaff(values: &[f64], cycle: usize, fast: usize, slow: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if cycle == 0 || fast == 0 || fast >= slow { return out; }
    let line: Vec<_> = ema_current(values, fast).iter().zip(ema_current(values, slow))
        .map(|(f, s)| f - s).collect();
    let d = ema_current(&schaff_stoch(&line, cycle), 3);
    let pff = ema_current(&schaff_stoch(&d, cycle), 3);
    let start = (slow + cycle - 2).min(values.len());
    out[start..].copy_from_slice(&pff[start..]);
    out
}

/// StochasticRelativeStrengthIndex.cs:78-115, RSI.cs:85-112, WilderMA.cs:76-81.
/// Its Current.Value is input.Value; K/D consume partial RSI and partial SMA.
pub fn stochrsi(values: &[f64], periods: [usize; 4], output: &str) -> Vec<f64> {
    let [rsi, stoch, k, d] = periods;
    let mut out = vec![f64::NAN; values.len()];
    if periods.contains(&0) || stoch > values.len() { return out; }
    let (mut gain, mut loss, mut gain_sum, mut loss_sum) = (0.0, 0.0, 0.0, 0.0);
    let mut rsi_values = vec![100.0; values.len()];
    for i in 1..values.len() {
        let change = values[i] - values[i - 1];
        let g = change.max(0.0);
        let l = (-change).max(0.0);
        if i < rsi {
            gain_sum += g; loss_sum += l;
            gain = gain_sum / i as f64; loss = loss_sum / i as f64;
        } else {
            let alpha = 1.0 / rsi as f64;
            gain = g * alpha + gain * (1.0 - alpha);
            loss = l * alpha + loss * (1.0 - alpha);
        }
        rsi_values[i] = if (loss * 1e10).round_ties_even() == 0.0 { 100.0 }
            else { 100.0 - 100.0 / (1.0 + gain.max(0.0) / loss.max(0.0)) };
    }
    let raw: Vec<_> = rsi_values.windows(stoch).map(|w| {
        let lo = w.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = w.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if hi == lo { 100.0 } else { 100.0 * (w[w.len() - 1] - lo) / (hi - lo) }
    }).collect();
    let ks = partial_sma(&raw, k);
    let ds = partial_sma(&ks, d);
    for i in rsi + stoch + k.max(d) - 1..values.len() {
        out[i] = match output { "stochrsi_k" => ks[i + 1 - stoch],
            "stochrsi_d" => ds[i + 1 - stoch], _ => values[i] };
    }
    out
}

/// TrueStrengthIndex.cs:83-110. Of(..., true) starts each child on parent
/// readiness. Over's MathError suppresses updates on zero absolute change.
pub fn tsi(values: &[f64], long: usize, short: usize, signal: usize, signal_output: bool) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if long == 0 || short == 0 || signal == 0 || long >= values.len() { return out; }
    let changes: Vec<_> = values.windows(2).map(|w| w[1] - w[0]).collect();
    let first = ema(&changes, long);
    let abs_first = ema(&changes.iter().map(|v| v.abs()).collect::<Vec<_>>(), long);
    let second = ema_current(&first[long - 1..], short);
    let abs_second = ema_current(&abs_first[long - 1..], short);
    let (mut current, mut current_signal, mut seed) = (0.0, 0.0, 0.0);
    let mut count = 0;
    for (j, (&numerator, denominator)) in second.iter().zip(abs_second).enumerate() {
        if denominator != 0.0 {
            current = 100.0 * numerator / denominator;
            count += 1;
            if count <= signal { seed += current; }
            if count == signal { current_signal = seed / signal as f64; }
            else if count > signal {
                let alpha = 2.0 / (signal + 1) as f64;
                current_signal = current * alpha + current_signal * (1.0 - alpha);
            }
        }
        let i = j + long;
        if i + 1 >= long + short {
            out[i] = if signal_output { current_signal } else { current };
        }
    }
    out
}

/// UltimateOscillator.cs:86-120. First bar does not feed sums; a zero range
/// retains Current.Value (initially 50), rather than becoming missing.
pub fn ultosc(candles: &[Candle], periods: [usize; 3]) -> Vec<f64> {
    let mut out = vec![f64::NAN; candles.len()];
    if periods.contains(&0) { return out; }
    let mut bp = Vec::new();
    let mut tr = Vec::new();
    let mut current = 50.0;
    let ready = *periods.iter().max().unwrap();
    for i in 1..candles.len() {
        let c = &candles[i];
        let previous = candles[i - 1].close;
        bp.push(c.close - c.low.min(previous));
        tr.push((c.high - c.low).max((c.high - previous).abs()).max((c.low - previous).abs()));
        if i < ready { continue; }
        let ranges = periods.map(|p| tr[i - p..i].iter().sum::<f64>());
        if ranges.iter().all(|v| *v != 0.0) {
            let averages: Vec<_> = periods.iter().zip(ranges).map(|(p, range)|
                bp[i - p..i].iter().sum::<f64>() / range).collect();
            current = 100.0 * (4.0 * averages[0] + 2.0 * averages[1] + averages[2]) / 7.0;
        }
        out[i] = current;
    }
    out
}

/// LeastSquaresMovingAverage.cs:59,84-97: Fit.Line uses x=1..period.
/// period=1 has no defined slope and is rejected by shared preparation.
pub fn regression(values: &[f64], period: usize, output: &str) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    if period < 2 { return out; }
    let mean_x = (period + 1) as f64 / 2.0;
    let variance: f64 = (1..=period).map(|x| (x as f64 - mean_x).powi(2)).sum();
    for (i, window) in values.windows(period).enumerate() {
        let mean_y = window.iter().sum::<f64>() / period as f64;
        let slope = window.iter().enumerate().map(|(x, y)|
            (x as f64 + 1.0 - mean_x) * (y - mean_y)).sum::<f64>() / variance;
        let intercept = mean_y - slope * mean_x;
        out[i + period - 1] = match output { "regression_slope" => slope,
            "regression_intercept" => intercept, _ => intercept + slope * period as f64 };
    }
    out
}
