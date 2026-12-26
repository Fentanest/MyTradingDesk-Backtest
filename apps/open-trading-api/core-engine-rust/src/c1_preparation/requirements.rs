//! Typed, checked requirements for the complete existing builder/DSL inventory.
//! First-finite is not proof. Missing registry rows are a rollout error, not a
//! reason to relabel an existing supported strategy as user-unsupported.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const LIMIT: u64 = 100_000;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unavailable {
    Parameter,
    RequirementLimit,
    UnsupportedRequirement,
    RegistryMissing,
    ObservationStartPending,
    ObservationCapacity,
    Insufficient,
    ExplicitGap,
    InvalidInput,
    WindowAuthority,
    Identity,
    Generation,
}
pub type Checked<T> = Result<T, Unavailable>;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub bars: u64,
    pub window_authority: bool,
    pub grouped: bool,
    pub recursive: bool,
}
pub fn count(n: u64) -> Checked<u64> {
    if n > LIMIT {
        Err(Unavailable::RequirementLimit)
    } else {
        Ok(n)
    }
}
pub fn add(a: u64, b: u64) -> Checked<u64> {
    count(a.checked_add(b).ok_or(Unavailable::RequirementLimit)?)
}
pub fn mul(a: u64, b: u64) -> Checked<u64> {
    count(a.checked_mul(b).ok_or(Unavailable::RequirementLimit)?)
}
pub fn integer(n: f64, minimum: u64) -> Checked<u64> {
    if !n.is_finite() || n < minimum as f64 || n.fract() != 0.0 {
        return Err(Unavailable::Parameter);
    };
    if n > LIMIT as f64 {
        return Err(Unavailable::RequirementLimit);
    };
    Ok(n as u64)
}
pub fn divergence(l: u64, s: u64, e: u64) -> Checked<u64> {
    if l > s {
        add(l, s.max(e))
    } else {
        Ok(count(l)?.max(add(mul(2, s)?, 1)?))
    }
}
/// contracts/strategy/macd-divergence-c1.json: every MACD-line value in the
/// candidate window must exist, including when L <= S (no eligible pivots).
pub fn macd_divergence(l: u64, s: u64, e: u64) -> Checked<u64> {
    Ok(divergence(l,s,e)?.max(add(l,e)?))
}
pub(super) fn period_keys() -> &'static [&'static str] {
    &[
        "period",
        "fast",
        "slow",
        "signal",
        "k_period",
        "d_period",
        "up_period",
        "down_period",
        "left_bars",
        "right_bars",
        "tenkan",
        "kijun",
        "senkou_b",
        "atr_period",
        "lookback_bars",
        "window_bars",
        "baseline_window_bars",
        "fast_period",
        "slow_period",
        "opening_bars",
        "pivot_span",
        "trend_period",
        "rsi_period",
        "regime_lookback",
        "slope_lookback",
        "atr_long_period",
        "volume_period",
        "group_bars",
    ]
}
pub fn builder(
    id: &str,
    output: &str,
    params: &BTreeMap<String, Value>,
    offset: u64,
) -> Checked<Requirement> {
    for (k, v) in params {
        if period_keys().contains(&k.as_str()) || k == "offset_bars" {
            let n = match v {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.parse::<f64>().ok(),
                _ => None,
            }
            .ok_or(Unavailable::Parameter)?;
            integer(n, if k == "offset_bars" { 0 } else { 1 })?;
        }
    }
    match id {
        "beta" | "alpha" => {
            let p = params
                .get("period")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(252.0);
            return req(add(integer(p, 1)?, 1)?, offset, false, false, false);
        }
        "change" => return req(1, offset, false, false, false),
        "price_source" => {
            return if [
                "open", "high", "low", "close", "volume", "change", "price", "value",
            ]
            .contains(&output)
            {
                req(1, offset, false, false, false)
            } else {
                Err(Unavailable::InvalidInput)
            }
        }
        _ => {}
    }
    let resolved = crate::indicator_map::resolve_indicator(id, output, params)
        .ok_or(Unavailable::UnsupportedRequirement)?;
    native(&resolved.name, &resolved.params, offset)
}
// U36A/B/C/D only: promote the existing checked requirement at execution preparation.
// Keep missing bars in the observation layer; invalid parameters are preparation errors.
fn u36_parameter_rule(id: &str) -> Option<&'static str> {
    Some(match id {
        "ad" | "adl" => "no constructor parameters",
        "adxr" | "adx" | "adx_plus_di" | "adx_minus_di" | "cho" | "cmf" | "force"
        | "kvo" | "kvo_signal" | "mfi" | "natr" =>
            "periods must be positive integers; multiplier must be finite",
        "supertrend" | "supertrend_direction" => "period must be a positive integer; multiplier is required and must be finite",
        "ppo" | "ppo_signal" | "ppo_hist" | "schaff" => "positive integer periods; fast < slow",
        "regression" | "regression_slope" | "regression_intercept" => "period must be an integer >= 2 (defined regression slope)",
        "kst" | "kst_signal" | "stochrsi" | "stochrsi_k" | "stochrsi_d"
        | "tsi" | "tsi_signal" | "ultosc" => "all periods must be positive integers",
        "hma" => "period must be an integer >= 2",
        "frama" => "period must be a positive even integer",
        "zlema" => "period must be an integer >= 3 (rounded Delay period > 0)",
        "alma" => "period must be a positive integer; int(sigma) != 0; offset in [0,1]",
        "ao" => "fast and slow must be positive integers",
        "coppock" => "short_roc, long_roc and wma must be positive integers",
        "mass_index" => "ema_period and sum_period must be positive integers",
        "bop" => "no constructor parameters",
        "chop" => "period must be an integer >= 2 (log10(period) denominator must be nonzero)",
        "dema" | "kama" | "lwma" | "t3" | "tema" | "trima" | "vidya" | "wma"
        | "cmo" | "dpo" | "fisher" | "logr" | "trix" =>
            "period must be a positive integer; numeric parameters must be finite",
        _ => return None,
    })
}

pub(crate) fn u36_parameter_error(id: &str, path: &str, reason: &Unavailable) -> String {
    format!("INDICATOR_PARAMETER_INVALID: {path}: {id}: {reason:?}; {}",
        u36_parameter_rule(id).unwrap_or("invalid indicator parameters"))
}

pub(crate) fn validate_u36_builder(
    id: &str, output: &str, params: &BTreeMap<String, Value>, path: &str,
) -> Result<(), String> {
    if u36_parameter_rule(id).is_none() { return Ok(()); }
    // Supplied invalid values must not fall through indicator_map's defaults.
    for (key, value) in params {
        if ["period", "sigma", "offset", "volume_factor", "fast", "slow",
            "short_roc", "long_roc", "wma", "ema_period", "sum_period",
            "roc1", "roc2", "roc3", "roc4", "cycle", "rsi_period", "stoch_period", "k_period", "d_period",
            "long_period", "short_period", "signal_period", "period1", "period2", "period3", "signal", "multiplier"].contains(&key.as_str())
            && !value.as_f64().or_else(|| value.as_str().and_then(|s| s.parse().ok()))
                .is_some_and(f64::is_finite)
        {
            return Err(u36_parameter_error(id, &format!("{path}.{key}"), &Unavailable::Parameter));
        }
    }
    match builder(id, output, params, 0) {
        Err(reason @ (Unavailable::Parameter | Unavailable::RequirementLimit)) =>
            Err(u36_parameter_error(id, path, &reason)),
        _ => Ok(()), // Output/name errors retain their existing preparation diagnostics.
    }
}

pub(crate) fn validate_u36_native(id: &str, params: &[f64], path: &str) -> Result<(), String> {
    if u36_parameter_rule(id).is_none() { return Ok(()); }
    native(id, params, 0).map(|_| ()).map_err(|reason| u36_parameter_error(id, path, &reason))
}

fn req(
    bars: u64,
    offset: u64,
    window: bool,
    grouped: bool,
    recursive: bool,
) -> Checked<Requirement> {
    Ok(Requirement {
        bars: add(bars, offset)?,
        window_authority: window,
        grouped,
        recursive,
    })
}
pub fn native(name: &str, params: &[f64], offset: u64) -> Checked<Requirement> {
    if let Some(period) = crate::candlestick::native_warmup(name) {
        return req(add(period as u64, integer(params.first().copied().unwrap_or(0.0), 0)?)?, offset, false, false, false);
    }
    let p = |i: usize| integer(params.get(i).copied().unwrap_or(0.0), 1);
    let o = |i: usize| integer(params.get(i).copied().unwrap_or(0.0), 0);
    if params.iter().any(|n| !n.is_finite()) {
        return Err(Unavailable::Parameter);
    }
    let recursive = matches!(
        name,
        "ema"
            // MFI also preserves the first flow comparison against previous typical price.
            | "ad" | "adl" | "adxr" | "adx_plus_di" | "adx_minus_di" | "cho" | "force"
            | "kvo" | "kvo_signal" | "mfi" | "natr" | "supertrend" | "supertrend_direction"
            | "volume_ema" | "session_vwap"
            // KST signal includes pre-ready KST history beyond its parent readiness window.
            | "kst_signal"
            | "ppo" | "ppo_signal" | "ppo_hist" | "schaff"
            | "stochrsi" | "stochrsi_k" | "stochrsi_d" | "tsi" | "tsi_signal" | "ultosc"
            | "cmo" | "fisher" | "trix" | "mass_index"
            | "dema" | "tema" | "t3" | "kama" | "vidya" | "wma" | "frama" | "zlema"
            | "rsi"
            | "macd"
            | "macd_signal"
            | "macd_hist"
            | "obv"
            | "sar"
            | "atr"
            | "adx"
            | "apo"
            | "ema_distance_pct"
            | "keltner_upper"
            | "keltner_middle"
            | "keltner_lower"
            | "atr_trailing_stop"
            | "rsi_regime_bull"
            | "rsi_regime_bear"
            | "ma_gap_pct"
            | "ma_gap_change_pct"
            | "pivot_high"
            | "pivot_low"
            | "consecutive_up"
            | "consecutive_down"
    );
    let recursive = recursive
        || name.contains("divergence")
        || name.starts_with("adaptive_exit_")
        || name.starts_with("supercycle_")
        || name.starts_with("higher_tf_");
    let mut authority = false;
    let mut grouped = false;
    let n = match name {
        "price_source" | "open" | "high" | "low" | "close" | "volume" | "change" => 1,
        "beta" | "alpha" => {
            let period = params.first().copied().unwrap_or(252.0);
            add(integer(period, 1)?, 1)?
        }
        "ad" | "adl" => 1,
        "adxr" => mul(p(0)?, 3)? - 1,
        "adx_plus_di" | "adx_minus_di" => mul(p(0)?, 2)?,
        "cho" => p(0)?.max(p(1)?),
        "cmf" | "mfi" => p(0)?,
        "force" | "natr" => add(p(0)?, 1)?,
        "kvo" | "kvo_signal" => add(p(0)?.max(p(1)?).max(p(2)?), 2)?,
        "supertrend" | "supertrend_direction" => {
            // LEAN 17744 requires multiplier; an explicit zero remains valid.
            params.get(1).ok_or(Unavailable::Parameter)?;
            p(0)?
        }
        "kst" | "kst_signal" => add(p(0)?, p(1)?)?.max(add(p(2)?, p(3)?)?).max(35),
        "ppo" | "ppo_signal" | "ppo_hist" => {
            let (fast, slow) = (p(0)?, p(1)?);
            if fast >= slow { return Err(Unavailable::Parameter); }
            mul(slow, 2)? - 1
        }
        "schaff" => {
            let (cycle, fast, slow) = (p(0)?, p(1)?, p(2)?);
            if fast >= slow { return Err(Unavailable::Parameter); }
            add(slow, cycle)? - 1
        }
        "stochrsi" | "stochrsi_k" | "stochrsi_d" => add(add(p(0)?, p(1)?)?, p(2)?.max(p(3)?))?,
        "tsi" | "tsi_signal" => { p(2)?; add(p(0)?, p(1)?)? }
        "ultosc" => add(p(0)?.max(p(1)?).max(p(2)?), 1)?,
        "regression" | "regression_slope" | "regression_intercept" => {
            let period = p(0)?;
            if period < 2 { return Err(Unavailable::Parameter); }
            period
        }
        "ao" => p(0)?.max(p(1)?),
        "bop" => 1,
        "cmo" => add(p(0)?, 1)?,
        "coppock" => add(p(0)?.max(p(1)?), p(2)?)?,
        "dpo" => p(0)?.max(add(p(0)? / 2, 2)?),
        "fisher" | "logr" => p(0)?,
        "chop" => {
            let period = p(0)?;
            // LEAN 17744 accepts 1, but ChoppinessIndex.cs divides by log10(period).
            if period < 2 { return Err(Unavailable::Parameter); }
            period
        }
        "trix" => add(mul(p(0)? - 1, 3)?, 2)?,
        "mass_index" => add(mul(p(0)? - 1, 2)?, p(1)?)?,
        // LEAN 17744 IsReady, including rounded HMA/ZLEMA child periods.
        "lwma" | "trima" | "wma" => p(0)?,
        "alma" => {
            let sigma = params.get(1).copied().unwrap_or(6.0).trunc();
            let offset = params.get(2).copied().unwrap_or(0.85);
            if sigma == 0.0 || !(0.0..=1.0).contains(&offset) {
                return Err(Unavailable::Parameter);
            }
            p(0)?
        }
        "dema" => add(mul(p(0)? - 1, 2)?, 1)?,
        "tema" => add(mul(p(0)? - 1, 3)?, 1)?,
        "t3" => add(mul(p(0)? - 1, 6)?, 1)?,
        "hma" => {
            let period = p(0)?;
            if period < 2 { return Err(Unavailable::Parameter); }
            add(period, (period as f64).sqrt().round_ties_even() as u64 - 1)?
        }
        "kama" | "vidya" => add(p(0)?, 1)?,
        "frama" => {
            let period = p(0)?;
            if !period.is_multiple_of(2) { return Err(Unavailable::Parameter); }
            period
        }
        "zlema" => {
            let period = p(0)?;
            let lag = ((period - 1) as f64 / 2.0).round_ties_even() as u64;
            if lag == 0 { return Err(Unavailable::Parameter); }
            add(period, lag)?
        }
        "ma" | "sma" | "ema" | "volume_sma" | "std" | "variance" | "midpoint" | "midprice"
        | "cci" | "williams_r" | "disparity" | "ema_distance_pct" | "vwap" | "vwma"
        | "bb_upper" | "bb_middle" | "bb_lower" | "bb_percent_b" | "bb_bandwidth"
        | "volume_ema" | "turnover" | "donchian_upper" | "donchian_lower"
        | "foreign_net_buy" | "foreign_net_buy_qty"
        | "foreign_net_buy_consecutive" | "foreign_net_buy_days"
        | "inst_net_buy" | "inst_net_buy_qty"
        | "inst_net_buy_consecutive" | "inst_net_buy_days"
        | "retail_net_buy" | "retail_net_buy_qty"
        | "retail_net_buy_consecutive" | "retail_net_buy_days"
        | "keltner_upper" | "keltner_middle" | "keltner_lower" | "accbands_upper"
        | "accbands_middle" | "accbands_lower" | "highest" | "lowest" | "max" | "min"
        | "maximum" | "minimum" | "atr" => p(0)?,
        "rsi" | "roc" | "returns" | "momentum" | "augen" | "volatility_ind" | "volume_spike"
        | "vortex_plus" | "vortex_minus" | "eom" => add(p(0)?, 1)?,
        "adx" => mul(p(0)?, 2)?,
        "rvi" => add(p(0)?, 3)?,
        "macd" | "apo" => {
            if name == "macd" && params.len() > 2 {
                p(2)?;
            }
            p(0)?.max(p(1)?)
        }
        "macd_signal" | "macd_hist" => add(p(0)?.max(p(1)?), p(2)? - 1)?,
        "stoch_k" | "stoch_d" => {
            let smooth_k = if params.len() > 2 { p(2)? } else { 1 };
            let k = add(p(0)?, smooth_k - 1)?;
            if name == "stoch_k" {
                k
            } else {
                add(k, if params.len() > 1 { p(1)? } else { 3 } - 1)?
            }
        }
        "aroon_up" | "aroon_down" => add(p(0)?, 1)?,
        "aroon" => add(p(0)?.max(p(1)?), 1)?,
        "pivot_high" | "pivot_low" => add(add(p(0)?, p(1)?)?, 1)?,
        "obv" | "ibs" | "session_vwap" => 1,
        "sar" | "consecutive_up" | "consecutive_down" => 2,
        "volume_ratio" => add(p(0)?, p(1)?)?,
        "ichimoku_tenkan" => {
            p(1)?;
            p(2)?;
            p(0)?
        }
        "ichimoku_kijun" => {
            p(0)?;
            p(2)?;
            p(1)?
        }
        "ichimoku_senkou_a" => {
            p(2)?;
            add(p(0)?.max(p(1)?), p(1)?)?
        }
        "ichimoku_senkou_b" => {
            p(0)?;
            add(p(2)?, p(1)?)?
        }
        "ichimoku_chikou" => {
            p(0)?;
            p(2)?;
            add(p(1)?, 1)?
        }
        "atr_trailing_stop" => p(0)?.max(add(p(1)?, p(3)?)?),
        "range_compression" => add(add(p(0)?, p(1)?)?, p(2)?)?,
        "ma_gap_pct" => p(0)?.max(p(1)?),
        "ma_gap_change_pct" => add(p(0)?.max(p(1)?), p(2)?)?,
        "highest_high" | "lowest_low" => add(p(0)?, o(1)?)?,
        "high_pullback_level" | "low_rebound_level" | "high_breakout_level" => add(p(0)?, o(1)?)?,
        "lower_high_count" | "higher_low_count" => {
            if p(0)? < 2 {
                return Err(Unavailable::Parameter);
            };
            add(p(0)?, p(1)?)?
        }
        "rsi_regime_bull" | "rsi_regime_bear" => add(p(0)?, p(1)?)?,
        "macd_divergence_bull" | "macd_divergence_bear" => {
            p(2)?;
            macd_divergence(p(4)?, p(3)?, p(0)?.max(p(1)?) - 1)?
        }
        "rsi_divergence_bull" | "rsi_divergence_bear" => divergence(p(2)?, p(1)?, p(0)?)?,
        "stochastic_divergence_bull" | "stochastic_divergence_bear" => {
            divergence(p(3)?, p(2)?, add(p(0)?, p(1)?)? - 2)?
        }
        "adaptive_exit_trail_level"
        | "adaptive_exit_inhibit_exit"
        | "adaptive_exit_allow_exit"
        | "adaptive_exit_overheat_exit"
        | "adaptive_exit_bull_mode"
        | "adaptive_exit_trail_pct" => add(p(0)?, p(1)?)?.max(p(2)?).max(add(p(3)?, p(4)?)?),
        "supercycle_regime_active" | "supercycle_regime_score" => add(p(0)?, p(1)?)?
            .max(add(p(2)?, p(3)?)?)
            .max(p(5)?)
            .max(p(6)?)
            .max(add(p(8)?, 1)?),
        "higher_tf_ema" => {
            grouped = true;
            mul(p(0)?, p(1)?)?
        }
        "higher_tf_rsi_regime_bull" | "higher_tf_rsi_regime_bear" => {
            grouped = true;
            mul(p(0)?, add(p(1)?, p(2)?)?)?
        }
        "opening_range_high"
        | "opening_range_low"
        | "opening_range_mid"
        | "opening_range_range_pct" => {
            authority = true;
            p(0)?
        }
        "time_window_guard_allow_entry"
        | "time_window_guard_force_exit"
        | "time_window_guard_overnight_allowed" => {
            for i in 0..3 {
                let h = o(i)?;
                if h / 100 > 23 || h % 100 > 59 {
                    return Err(Unavailable::Parameter);
                }
            }
            1
        }
        _ => return Err(Unavailable::UnsupportedRequirement),
    };
    req(n, offset, authority, grouped, recursive)
}

// ───────── minute reproducibility rule table (BT #108 / WTS #134 shared) ─────────
// Single definition of when a minute-fixed strategy is reproducible between the
// full BT history and a bounded live window (`MAX_BARS`). WTS syncs this file.

/// Largest input-line window (bars) a minute strategy may require.
pub const MAX_BARS: u64 = 2048;
/// `ln(1e6)`: recursive filters are seeded from a finite window until the seed
/// contribution is below 1e-6.
const CONVERGENCE_LN: f64 = 13.815_510_557_964_274;

/// Wilder smoothing (`alpha = 1/p`) warm-up: `ceil(ln(1e6)/-ln(1-1/p)) + p + 1`.
/// `wilder_convergence(14) == 202`.
pub fn wilder_convergence(period: u64) -> u64 {
    if period <= 1 {
        return period + 1;
    }
    let p = period as f64;
    (CONVERGENCE_LN / -(1.0 - 1.0 / p).ln()).ceil() as u64 + period + 1
}

/// EMA (`alpha = 2/(p+1)`) warm-up: `ceil(ln(1e6)/-ln(1-alpha)) + p`.
/// `ema_convergence(26) == 206`.
pub fn ema_convergence(period: u64) -> u64 {
    if period <= 1 {
        return period;
    }
    let alpha = 2.0 / (period as f64 + 1.0);
    (CONVERGENCE_LN / -(1.0 - alpha).ln()).ceil() as u64 + period
}

/// Fixed re-seed window (higher bars) of minute `higher_tf_ema`: `3 * period`.
/// 1e-6 convergence (~7 periods) does not fit `MAX_BARS` for `group_bars = 15,
/// period = 14` (KR 5 days, US 2 days); 3 periods keeps the seed error of the
/// SMA-seeded EMA below 0.3% of the seed gap and fits both markets.
pub fn higher_tf_ema_window(period: u64) -> u64 {
    period.saturating_mul(3)
}
/// Fixed re-seed window (higher bars) of minute `higher_tf_rsi_regime_*`.
pub fn higher_tf_rsi_window(period: u64, lookback: u64) -> u64 {
    period.saturating_mul(4).saturating_add(lookback)
}
/// Fixed window (bars) of minute `stochastic_divergence`.
pub fn stochastic_divergence_window(k: u64, d: u64, pivot_span: u64, lookback: u64) -> u64 {
    lookback + pivot_span + (k + d - 1)
}
/// Fixed window (bars) of minute `rsi_divergence`.
pub fn rsi_divergence_window(period: u64, pivot_span: u64, lookback: u64) -> u64 {
    wilder_convergence(period) + lookback + pivot_span
}
/// Fixed window (bars) of minute `macd_divergence`.
pub fn macd_divergence_window(fast: u64, slow: u64, pivot_span: u64, lookback: u64) -> u64 {
    ema_convergence(fast.max(slow)) + lookback + pivot_span
}

/// Trading-day line length in minutes (shortest, longest) of the input line a
/// minute strategy reads. The selected session is only the order window, never an
/// indicator input filter.
///
/// KRX (`J`): 330 (delayed 10:00 open, e.g. CSAT day) / 390.
/// NXT/UN (`NX`, `UN`): 580 (confirmed delayed-open days 20250304 · 20251113 ·
/// 20260102 in `contracts/fixtures/nxt-calendar/boundary-fixtures.json`: 10:00
/// open, break 15:20/16:20 to 15:40/16:40, close 20:00 = 580 / 579.5 slot
/// minutes) / 720 (08:00-20:00).
/// US `pre+regular+after` line: 780 (early close 04:00-17:00 ET) / 960 (04:00-20:00 ET).
pub const KRX_LINE_MINUTES: (u64, u64) = (330, 390);
pub const NXT_LINE_MINUTES: (u64, u64) = (580, 720);
pub const US_LINE_MINUTES: (u64, u64) = (780, 960);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinuteLine {
    /// KRX (`J`).
    KrKrx,
    /// NXT (`NX`) or unified (`UN`).
    KrNxtUnified,
    /// Korean market while the venue is unknown: shortest KRX day, longest NXT day.
    KrAny,
    /// US `pre+regular+after` line, 04:00-20:00 ET.
    Us,
}

impl MinuteLine {
    /// Korean line of a request venue (`krx` | `nxt` | `unified`); unknown -> `KrAny`.
    pub fn kr(venue: Option<&str>) -> Self {
        match venue.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("krx" | "j") => Self::KrKrx,
            Some("nxt" | "nx" | "unified" | "un" | "sor") => Self::KrNxtUnified,
            _ => Self::KrAny,
        }
    }
    /// (shortest, longest) trading-day line length in minutes.
    pub const fn day_minutes(self) -> (u64, u64) {
        match self {
            Self::KrKrx => KRX_LINE_MINUTES,
            Self::KrNxtUnified => NXT_LINE_MINUTES,
            Self::KrAny => (KRX_LINE_MINUTES.0, NXT_LINE_MINUTES.1),
            Self::Us => US_LINE_MINUTES,
        }
    }
    /// (B_min, B_max) bars per trading day for a `tf_min`-minute timeframe.
    pub fn bars_per_day(self, tf_min: u64) -> (u64, u64) {
        let (lo, hi) = self.day_minutes();
        (lo / tf_min.max(1), hi.div_ceil(tf_min.max(1)))
    }
}

/// Why a minute indicator cannot be proven reproducible from a bounded window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinuteRule {
    /// A recursive indicator without a convergence formula in this table (today
    /// `sar`, `kama`, `supertrend`, `mfi`, ...). A full BT history still computes it,
    /// so BT keeps accepting it; a bounded live window (WTS #134 Phase B) decides
    /// for itself. `supercycle_*`, `adaptive_exit_*`, `rsi_regime_*`, `atr_trailing_stop`,
    /// `ema_distance_pct`, `apo` and `keltner_*` have explicit formulas and are `Ok`.
    Unconfirmed,
    /// The strategy cannot be reproduced: `MAX_BARS` overflow or a `higher_tf`
    /// group that never completes on the shortest trading day.
    Reject(String),
}

fn minute_limit(bars: u64) -> Result<u64, MinuteRule> {
    if bars > MAX_BARS {
        Err(MinuteRule::Reject(format!(
            "분봉 재현에 필요한 봉이 {bars}개로 상한 {MAX_BARS}개를 넘습니다. 기간을 줄이거나 지표 설정을 낮추세요."
        )))
    } else {
        Ok(bars)
    }
}

/// Bars a minute-fixed strategy needs for `name(params)` to be identical
/// between BT and a bounded live window, or a Korean reason ([`MinuteRule`]).
/// `params` are the runtime (`resolve_indicator`) parameters.
pub fn minute_reproducibility_bars(
    name: &str,
    params: &[f64],
    line: MinuteLine,
    tf_min: u64,
) -> Result<u64, MinuteRule> {
    let p = |i: usize| {
        integer(params.get(i).copied().unwrap_or(0.0), 1)
            .map_err(|_| MinuteRule::Reject(format!("{name}: 기간 값이 올바르지 않습니다.")))
    };
    let (b_min, b_max) = line.bars_per_day(tf_min);
    let base = native(name, params, 0)
        .map_err(|e| MinuteRule::Reject(format!("{name}: 요구 봉을 계산할 수 없습니다({e:?}).")))?;
    let bars = match name {
        "obv" | "session_vwap" => b_max,
        "ema" | "volume_ema" => ema_convergence(p(0)?),
        "rsi" => wilder_convergence(p(0)?),
        "atr" => wilder_convergence(p(0)?),
        // Two Wilder stages (ADX14 = 404).
        "adx" => 2 * wilder_convergence(p(0)?),
        "adx_plus_di" | "adx_minus_di" => wilder_convergence(p(0)?) + p(0)?,
        "ema_distance_pct" | "keltner_middle" => ema_convergence(p(0)?),
        "apo" => ema_convergence(p(0)?.max(p(1)?)),
        "keltner_upper" | "keltner_lower" => ema_convergence(p(0)?).max(wilder_convergence(p(0)?)),
        "atr_trailing_stop" => wilder_convergence(p(0)?),
        "rsi_regime_bull" | "rsi_regime_bear" => wilder_convergence(p(0)?) + p(1)?,
        // Finite-window or run-length indicators: the plain requirement is exact.
        "consecutive_up" | "consecutive_down" | "pivot_high" | "pivot_low" | "ma_gap_pct"
        | "ma_gap_change_pct" => base.bars,
        n if n.starts_with("adaptive_exit_") => {
            ema_convergence(p(2)?).max(wilder_convergence(p(3)?) + p(4)?)
        }
        n if n.starts_with("supercycle_") => (ema_convergence(p(0)?) + p(1)?)
            .max(wilder_convergence(p(2)?) + p(3)?)
            .max(wilder_convergence(p(5)?))
            .max(wilder_convergence(p(6)?)),
        "macd" | "macd_signal" | "macd_hist" => {
            ema_convergence(p(0)?.max(p(1)?)) + if name == "macd" { 0 } else { ema_convergence(p(2)?) }
        }
        "macd_divergence_bull" | "macd_divergence_bear" => {
            macd_divergence_window(p(0)?, p(1)?, p(3)?, p(4)?)
        }
        "rsi_divergence_bull" | "rsi_divergence_bear" => rsi_divergence_window(p(0)?, p(1)?, p(2)?),
        "stochastic_divergence_bull" | "stochastic_divergence_bear" => {
            stochastic_divergence_window(p(0)?, p(1)?, p(2)?, p(3)?)
        }
        "higher_tf_ema" | "higher_tf_rsi_regime_bull" | "higher_tf_rsi_regime_bear" => {
            let group = p(0)?;
            let window = if name == "higher_tf_ema" {
                higher_tf_ema_window(p(1)?)
            } else {
                higher_tf_rsi_window(p(1)?, p(2)?)
            };
            let per_short_day = b_min / group;
            if per_short_day == 0 {
                return Err(MinuteRule::Reject(format!(
                    "{name}: 묶음 봉 수({group})가 가장 짧은 거래일 봉 수({b_min})보다 커서 상위봉이 완성되지 않는 날이 있습니다."
                )));
            }
            window.div_ceil(per_short_day) * b_max + b_max
        }
        _ if base.recursive => {
            // `{name}` depends on its whole past; no convergence formula is confirmed.
            return Err(MinuteRule::Unconfirmed);
        }
        _ => base.bars,
    };
    minute_limit(bars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u36d_f1_supertrend_missing_multiplier_sol_counterexample() {
        // Sol native-parameter-probe.rs: supertrend(10) > 0.
        let params = vec![10.0];
        let error = validate_u36_native("supertrend", &params, "entry.conditions[0].left")
            .unwrap_err();
        assert!(error.starts_with("INDICATOR_PARAMETER_INVALID: entry.conditions[0].left"));
        assert_eq!(native("supertrend", &params, 0), Err(Unavailable::Parameter));
        assert_eq!(crate::strategy_build::build_custom_strategy_artifact(
            "invalid", "supertrend(10) > 0", None,
        ).unwrap_err(), error);

        let builder_params = BTreeMap::from([("period".into(), serde_json::json!(10))]);
        let resolved = crate::indicator_map::resolve_indicator("supertrend", "value", &builder_params)
            .unwrap();
        assert_eq!(resolved.params, vec![10.0, 3.0]);
        assert!(validate_u36_builder("supertrend", "value", &builder_params, "params").is_ok());
        assert!(validate_u36_native("supertrend", &[10.0, 0.0], "entry.conditions[0].left").is_ok());
        println!("{error}; builder={:?}; explicit multiplier=0 accepted", resolved.params);
    }

#[test]
fn minute_rule_table() {
    assert_eq!(wilder_convergence(14), 202);
    assert_eq!(ema_convergence(26), 206);
    assert_eq!(MinuteLine::KrAny.bars_per_day(5), (66, 144));
    assert_eq!(MinuteLine::Us.bars_per_day(1), (780, 960));
    // a KRX 1m `higher_tf_ema(15,14)` fits (1170 bars); the venue-blind line over-rejects NXT-sized days
    assert!(minute_reproducibility_bars("higher_tf_ema", &[15.0, 14.0], MinuteLine::kr(Some("krx")), 1).is_ok());
    assert!(minute_reproducibility_bars("higher_tf_ema", &[15.0, 14.0], MinuteLine::kr(Some("nxt")), 1).is_err());
    assert!(minute_reproducibility_bars("higher_tf_ema", &[15.0, 14.0], MinuteLine::kr(None), 1).is_err());
    // (group_bars, period) pairs from the work order fit MAX_BARS on every line at 5m.
    for line in [MinuteLine::KrAny, MinuteLine::Us] {
        for (g, p) in [(5.0, 20.0), (15.0, 14.0)] {
            let r = minute_reproducibility_bars("higher_tf_ema", &[g, p], line, 5);
            assert!(r.is_ok(), "{line:?} g={g} p={p}: {r:?}");
        }
    }
    assert!(matches!(minute_reproducibility_bars("higher_tf_ema", &[400.0, 20.0], MinuteLine::KrAny, 1),
        Err(MinuteRule::Reject(m)) if m.contains("완성되지")));
    assert!(matches!(minute_reproducibility_bars("higher_tf_ema", &[5.0, 700.0], MinuteLine::Us, 1),
        Err(MinuteRule::Reject(m)) if m.contains("상한")));
    assert_eq!(minute_reproducibility_bars("adx", &[14.0], MinuteLine::Us, 1), Ok(404));
    assert!(minute_reproducibility_bars("rsi_regime_bull", &[14.0, 3.0], MinuteLine::Us, 1).is_ok());
    assert!(matches!(minute_reproducibility_bars("kama", &[10.0], MinuteLine::Us, 1), Err(MinuteRule::Unconfirmed)));
    assert!(minute_reproducibility_bars("sma", &[20.0], MinuteLine::Us, 1).is_ok());
    assert!(minute_reproducibility_bars("rsi_divergence_bull", &[14.0, 3.0, 20.0], MinuteLine::Us, 1).unwrap() == 225);
}

#[test]
fn visible_prefix_count_limit() {
    assert_eq!(count(100001), Err(Unavailable::RequirementLimit));
}

#[test]
fn d579_builder_price_source_and_native_d575_sync() {
    let empty = BTreeMap::new();
    for out in ["open", "high", "low", "close", "volume", "change", "price", "value"] {
        assert_eq!(builder("price_source", out, &empty, 0).unwrap().bars, 1, "output={out}");
    }
    assert_eq!(builder("price_source", "bogus", &empty, 0), Err(Unavailable::InvalidInput));

    for name in ["price_source", "open", "high", "low", "close", "volume", "change"] {
        assert_eq!(native(name, &[], 0).unwrap().bars, 1, "native={name}");
    }
    for name in ["beta", "alpha"] {
        assert_eq!(native(name, &[], 0).unwrap().bars, 253, "default {name}");
        assert_eq!(native(name, &[60.0], 0).unwrap().bars, 61, "period {name}");
        assert_eq!(native(name, &[0.0], 0), Err(Unavailable::Parameter));
    }
    for name in ["foreign_net_buy_days", "inst_net_buy_days", "retail_net_buy_days"] {
        assert_eq!(native(name, &[5.0], 0).unwrap().bars, 5, "native={name}");
    }
    // stoch_k does not validate unused d parameter; stoch_d does.
    assert_eq!(native("stoch_k", &[14.0, 0.0, 3.0], 0).unwrap().bars, 16);
    assert_eq!(native("stoch_d", &[14.0, 0.0, 3.0], 0), Err(Unavailable::Parameter));
    assert_eq!(native("stoch_d", &[14.0, 3.0, 3.0], 0).unwrap().bars, 18);
}

}
