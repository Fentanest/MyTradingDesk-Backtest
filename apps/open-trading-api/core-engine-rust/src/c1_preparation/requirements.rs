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
            return if ["open", "high", "low", "close", "volume", "change"].contains(&output) {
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
        "supertrend" => "period must be a positive integer; multiplier is required and must be finite",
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
            | "kvo" | "kvo_signal" | "mfi" | "natr" | "supertrend"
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
        "ad" | "adl" => 1,
        "adxr" => mul(p(0)?, 3)? - 1,
        "adx_plus_di" | "adx_minus_di" => mul(p(0)?, 2)?,
        "cho" => p(0)?.max(p(1)?),
        "cmf" | "mfi" => p(0)?,
        "force" | "natr" => add(p(0)?, 1)?,
        "kvo" | "kvo_signal" => add(p(0)?.max(p(1)?).max(p(2)?), 2)?,
        "supertrend" => {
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
        | "bb_upper" | "bb_middle" | "bb_lower" | "donchian_upper" | "donchian_lower"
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
        "stoch_k" => p(0)?,
        "stoch_d" => add(p(0)?, if params.len() > 1 { p(1)?.max(3) } else { 3 } - 1)?,
        "aroon_up" | "aroon_down" => add(p(0)?, 1)?,
        "aroon" => add(p(0)?.max(p(1)?), 1)?,
        "pivot_high" | "pivot_low" => add(add(p(0)?, p(1)?)?, 1)?,
        "obv" | "ibs" => 1,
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
fn visible_prefix_count_limit() {
    assert_eq!(count(100001), Err(Unavailable::RequirementLimit));
}

}
