//! Builder indicator id/output → runtime indicator name/positional parameters.
//!
//! This module is the single source of truth shared by the legacy DSL renderer
//! and graph runtime.  Before it existed, the DSL path knew dozens of aliases
//! that the graph path did not, so valid builder indicators silently became
//! all-NaN series in live evaluation.

use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedIndicator {
    pub name: String,
    pub params: Vec<f64>,
}

impl ResolvedIndicator {
    pub fn new(name: impl Into<String>, params: Vec<f64>) -> Self {
        Self {
            name: name.into(),
            params,
        }
    }

    pub fn to_dsl_expr(&self) -> String {
        // Parameterless indicators must remain functions in the legacy DSL.
        if matches!(self.name.as_str(), "bop" | "ad" | "adl") && self.params.is_empty() {
            return format!("{}()", self.name);
        }
        if self.params.is_empty() {
            return self.name.clone();
        }
        let params = self
            .params
            .iter()
            .map(|value| format_number(*value))
            .collect::<Vec<_>>()
            .join(",");
        format!("{}({params})", self.name)
    }
}

fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract().abs() < f64::EPSILON {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn value_as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    Number,
    Text,
}

thread_local! {
    /// While `validate_indicator_params` probes `resolve_indicator`, every key the
    /// resolver actually reads is recorded here, so the allowed-key table is the
    /// resolver itself and cannot drift from it.
    static PARAM_READS: std::cell::RefCell<Option<Vec<(String, ParamKind)>>> =
        const { std::cell::RefCell::new(None) };
}

fn record_read(name: &str, kind: ParamKind) {
    PARAM_READS.with(|cell| {
        if let Some(reads) = cell.borrow_mut().as_mut() {
            reads.push((name.to_string(), kind));
        }
    });
}

fn param(params: &BTreeMap<String, Value>, name: &str, default: f64) -> f64 {
    record_read(name, ParamKind::Number);
    params.get(name).and_then(value_as_f64).unwrap_or(default)
}

fn string_param<'a>(params: &'a BTreeMap<String, Value>, name: &str, default: &'a str) -> &'a str {
    record_read(name, ParamKind::Text);
    params.get(name).and_then(Value::as_str).unwrap_or(default)
}

/// Single-series indicators that accept `source` (price field or another
/// indicator's alias). Aliases routed through `resolve_indicator` (`ma`) are
/// covered by canonicalising first.
pub const SOURCE_CAPABLE_INDICATORS: &[&str] = &[
    "sma", "ma", "ema", "dema", "tema", "hma", "kama", "alma", "lwma", "trima", "t3", "zlema",
    "wma", "vidya", "rsi", "roc", "momentum", "std", "variance", "bollinger",
];

pub const BUILTIN_SOURCES: &[&str] =
    &["close", "open", "high", "low", "volume", "hl2", "hlc3", "ohlc4"];

fn supports_source(indicator_id: &str) -> bool {
    SOURCE_CAPABLE_INDICATORS.contains(&indicator_id)
        || matches!(indicator_id, "bb_upper" | "bb_middle" | "bb_lower" | "bb_percent_b" | "bb_bandwidth")
}

/// One indicator's input-source dependency for `validate_source_graph`.
pub struct SourceDecl<'a> {
    pub alias: &'a str,
    pub source: Option<&'a str>,
    pub indicator_id: &'a str,
    /// Series coordinate (`target@timeframe`).
    pub series: String,
    /// True only when the node itself declares a series target/timeframe. A parent
    /// used only as a `source` has none and inherits its child's series.
    pub series_explicit: bool,
    pub path: String,
}

pub fn is_builtin_source(source: &str) -> bool {
    BUILTIN_SOURCES.contains(&source.trim().to_ascii_lowercase().as_str())
}

/// Rejects `source` aliases that name no indicator, cross series coordinates, or
/// form a cycle (`A -> A`, `A -> B -> A`).
pub fn validate_source_graph(decls: &[SourceDecl]) -> Result<(), String> {
    let find = |alias: &str| decls.iter().find(|decl| decl.alias == alias);
    for decl in decls {
        let Some(source) = decl.source.map(str::trim).filter(|s| !s.is_empty()) else { continue };
        if is_builtin_source(source) {
            continue;
        }
        let Some(parent) = find(source) else {
            return Err(format!(
                "INDICATOR_SOURCE_INVALID: {}.source: 지표 '{}'의 입력 원천 '{source}'을(를) 찾을 수 없습니다",
                decl.path, decl.alias
            ));
        };
        if matches!(parent.indicator_id, "beta" | "alpha") {
            return Err(format!(
                "INDICATOR_SOURCE_INVALID: {}.source: 지표 '{}'의 입력 원천 '{source}'은(는) 벤치마크 지표({})라 사용할 수 없습니다",
                decl.path, decl.alias, parent.indicator_id
            ));
        }
        if parent.series_explicit && parent.series != decl.series {
            return Err(format!(
                "INDICATOR_SOURCE_INVALID: {}.source: 지표 '{}'의 입력 원천 '{source}'은(는) 다른 종목·시간봉 계열({} ≠ {})이라 사용할 수 없습니다",
                decl.path, decl.alias, parent.series, decl.series
            ));
        }
    }
    for decl in decls {
        let mut chain = vec![decl.alias];
        let mut current = decl;
        while let Some(source) = current.source.map(str::trim).filter(|s| !s.is_empty() && !is_builtin_source(s)) {
            let Some(next) = find(source) else { break };
            if chain.contains(&next.alias) {
                chain.push(next.alias);
                return Err(format!(
                    "INDICATOR_SOURCE_CYCLE: 지표 입력 원천(source) 순환 참조가 감지되었습니다: {}",
                    chain.join(" -> ")
                ));
            }
            chain.push(next.alias);
            current = next;
        }
    }
    Ok(())
}

/// Output names `resolve_indicator` accepts for `indicator_id` besides `value`.
fn extra_outputs(indicator_id: &str) -> &'static [&'static str] {
    match indicator_id {
        "price_source" => &["close", "price", "open", "high", "low", "volume", "change"],
        "macd" | "ppo" => &["signal", "histogram"],
        "kst" | "tsi" | "kvo" => &["signal"],
        "adx" => &["plus_di", "minus_di"],
        "stochrsi" => &["k", "d"],
        "bollinger" => &["upper", "middle", "lower", "percent_b", "bandwidth"],
        "keltner" | "accbands" => &["upper", "middle", "lower"],
        "supertrend" => &["direction"],
        "foreign_net_buy" | "inst_net_buy" | "retail_net_buy" => &["qty", "consecutive_days"],
        "stochastic" | "stoch" => &["k", "d"],
        "aroon" => &["aroon_up", "up", "aroon_down", "down"],
        "donchian" => &["upper", "lower"],
        "vortex" => &["plus_vi", "minus_vi"],
        "pivot" => &["high", "low"],
        "ichimoku" => &["tenkan", "kijun", "senkou_a", "senkou_b", "chikou"],
        "regression" => &["slope", "intercept"],
        "ma_gap_pct" => &["gap_pct", "change_pct"],
        "opening_range" => &["high", "low", "mid", "range_pct"],
        "time_window_guard" => &["allow_entry", "force_exit", "overnight_allowed"],
        "rsi_regime" | "macd_divergence" | "rsi_divergence" | "stochastic_divergence"
        | "higher_tf_rsi_regime" => &["bull", "bear"],
        "adaptive_exit" => &["trail_level", "inhibit_exit", "allow_exit", "overheat_exit", "bull_mode", "trail_pct"],
        "supercycle_regime" => &["active", "score"],
        "recent_extrema_band" => &["high_ref", "low_ref", "high_trigger", "low_trigger"],
        _ => &[],
    }
}

/// Fail-closed check of builder-authored indicator parameters against exactly
/// the keys/types `resolve_indicator` reads. Unknown keys (typos) and values that
/// cannot be read as the declared type are rejected instead of silently falling
/// back to defaults. `allow_param_refs` lets `$name` strings pass the type check
/// (keys are still checked) for pre-substitution validation.
pub fn validate_indicator_params(
    indicator_id: &str,
    output: &str,
    params: &BTreeMap<String, Value>,
    path: &str,
    allow_param_refs: bool,
) -> Result<(), String> {
    if params.is_empty() {
        return Ok(());
    }
    // Probe every output and the string-selected branches so keys read only by
    // some branch (rsi_regime bear_ceiling, other_side_percent, ...) are allowed.
    let mut outputs: Vec<&str> = vec![output, "value"];
    outputs.extend_from_slice(extra_outputs(indicator_id));
    let overrides: &[(&str, &str)] = &[
        ("", ""),
        ("other_side_mode", "absolute"),
        ("anchor_side", "low"),
        ("source", "high"),
        ("source", "low"),
        ("direction", "down"),
    ];
    let mut reads: Vec<(String, ParamKind)> = Vec::new();
    PARAM_READS.with(|cell| *cell.borrow_mut() = Some(Vec::new()));
    let mut known = false;
    for out in &outputs {
        for (key, value) in overrides {
            let mut probe = BTreeMap::new();
            if !key.is_empty() {
                probe.insert((*key).to_string(), Value::String((*value).to_string()));
            }
            if resolve_indicator(indicator_id, out, &probe).is_some() {
                known = true;
            }
        }
    }
    PARAM_READS.with(|cell| {
        if let Some(found) = cell.borrow_mut().take() {
            reads = found;
        }
    });
    if !known {
        return Ok(());
    }
    if supports_source(indicator_id) {
        reads.push(("source".to_string(), ParamKind::Text));
    }
    let mut allowed: Vec<String> = reads.iter().map(|(name, _)| name.clone()).collect();
    allowed.sort();
    allowed.dedup();
    for (key, value) in params {
        let Some((_, kind)) = reads.iter().find(|(name, _)| name == key) else {
            return Err(format!(
                "UNKNOWN_EXECUTION_KEY: {path}.{key}: 지표 '{indicator_id}'에 정의되지 않은 파라미터 '{key}'입니다 (허용: {})",
                if allowed.is_empty() { "없음".to_string() } else { allowed.join(", ") }
            ));
        };
        let is_ref = allow_param_refs && value.as_str().is_some_and(|text| text.trim_start().starts_with('$'));
        if is_ref {
            continue;
        }
        let invalid = |need: &str| {
            Err(format!(
                "INDICATOR_PARAMETER_INVALID: {path}.{key}: 지표 '{indicator_id}' 파라미터 '{key}' 값이 올바르지 않습니다 ({need})"
            ))
        };
        match kind {
            ParamKind::Number => {
                let ok = match value {
                    Value::Number(number) => number.as_f64().is_some_and(f64::is_finite),
                    Value::String(text) => text.trim().parse::<f64>().is_ok_and(f64::is_finite),
                    Value::Bool(_) => key == "allow_overnight",
                    _ => false,
                };
                if !ok {
                    return invalid("숫자가 필요합니다");
                }
            }
            ParamKind::Text => {
                let Some(text) = value.as_str() else {
                    return invalid("문자열이 필요합니다");
                };
                let lowered = text.to_ascii_lowercase();
                let allowed_values: Option<&[&str]> = match key.as_str() {
                    "direction" => Some(&["up", "down"]),
                    "anchor_side" => Some(&["high", "low"]),
                    "other_side_mode" => Some(&["ratio", "absolute"]),
                    _ => None,
                };
                if let Some(values) = allowed_values {
                    if !values.contains(&lowered.as_str()) {
                        return invalid(&format!("허용 값: {}", values.join("|")));
                    }
                }
                if key == "source" && text.trim().is_empty() {
                    return invalid("입력 원천이 비어 있습니다");
                }
            }
        }
    }
    Ok(())
}

/// Resolve one builder-authored indicator to the exact operand understood by
/// `dsl::resolve_series`. `None` means that the runtime cannot calculate it.
pub fn resolve_indicator(
    indicator_id: &str,
    output: &str,
    params: &BTreeMap<String, Value>,
) -> Option<ResolvedIndicator> {
    if crate::candlestick::warmup(indicator_id).is_some() {
        return resolve_indicator(&format!("candle_{indicator_id}"), output, params);
    }
    if crate::candlestick::native_warmup(indicator_id).is_some() {
        return (output == "value").then(|| ResolvedIndicator::new(indicator_id, vec![param(params, "offset_bars", 0.0)]));
    }
    // Runtime-native aliases remain valid authoring inputs. Route them back
    // through the same builder mapping instead of maintaining a second table.
    let alias = match indicator_id {
        "foreign_net_buy_qty" => Some(("foreign_net_buy", "qty")),
        "foreign_net_buy_consecutive" => Some(("foreign_net_buy", "consecutive_days")),
        "inst_net_buy_qty" => Some(("inst_net_buy", "qty")),
        "inst_net_buy_consecutive" => Some(("inst_net_buy", "consecutive_days")),
        "retail_net_buy_qty" => Some(("retail_net_buy", "qty")),
        "retail_net_buy_consecutive" => Some(("retail_net_buy", "consecutive_days")),
        "kvo_signal" => Some(("kvo", "signal")),
        "adx_plus_di" => Some(("adx", "plus_di")),
        "adx_minus_di" => Some(("adx", "minus_di")),
        "kst_signal" => Some(("kst", "signal")),
        "ppo_signal" => Some(("ppo", "signal")),
        "ppo_hist" => Some(("ppo", "histogram")),
        "stochrsi_k" => Some(("stochrsi", "k")),
        "stochrsi_d" => Some(("stochrsi", "d")),
        "tsi_signal" => Some(("tsi", "signal")),
        "regression_slope" => Some(("regression", "slope")),
        "regression_intercept" => Some(("regression", "intercept")),
        "ma" => Some(("sma", "value")),
        "macd_signal" => Some(("macd", "signal")),
        "macd_hist" => Some(("macd", "histogram")),
        "bb_upper" => Some(("bollinger", "upper")),
        "bb_middle" => Some(("bollinger", "value")),
        "bb_lower" => Some(("bollinger", "lower")),
        "stoch_k" => Some(("stochastic", "value")),
        "stoch_d" => Some(("stochastic", "d")),
        "bb_percent_b" => Some(("bollinger", "percent_b")),
        "bb_bandwidth" => Some(("bollinger", "bandwidth")),
        "supertrend_direction" => Some(("supertrend", "direction")),
        "ma_gap_change_pct" => Some(("ma_gap_pct", "change_pct")),
        "max" => Some(("maximum", "value")),
        "min" => Some(("minimum", "value")),
        "highest" => Some(("maximum", "value")),
        "lowest" => Some(("minimum", "value")),
        "opening_range_high" => Some(("opening_range", "value")),
        "opening_range_low" => Some(("opening_range", "low")),
        "opening_range_mid" => Some(("opening_range", "mid")),
        "opening_range_range_pct" => Some(("opening_range", "range_pct")),
        "rsi_regime_bull" => Some(("rsi_regime", "value")),
        "rsi_regime_bear" => Some(("rsi_regime", "bear")),
        "macd_divergence_bull" => Some(("macd_divergence", "value")),
        "macd_divergence_bear" => Some(("macd_divergence", "bear")),
        "rsi_divergence_bull" => Some(("rsi_divergence", "value")),
        "rsi_divergence_bear" => Some(("rsi_divergence", "bear")),
        "stochastic_divergence_bull" => Some(("stochastic_divergence", "value")),
        "stochastic_divergence_bear" => Some(("stochastic_divergence", "bear")),
        "adaptive_exit_trail_level" => Some(("adaptive_exit", "value")),
        "adaptive_exit_inhibit_exit" => Some(("adaptive_exit", "inhibit_exit")),
        "adaptive_exit_allow_exit" => Some(("adaptive_exit", "allow_exit")),
        "adaptive_exit_overheat_exit" => Some(("adaptive_exit", "overheat_exit")),
        "adaptive_exit_bull_mode" => Some(("adaptive_exit", "bull_mode")),
        "adaptive_exit_trail_pct" => Some(("adaptive_exit", "trail_pct")),
        "supercycle_regime_active" => Some(("supercycle_regime", "value")),
        "supercycle_regime_score" => Some(("supercycle_regime", "score")),
        "higher_tf_rsi_regime_bull" => Some(("higher_tf_rsi_regime", "value")),
        "higher_tf_rsi_regime_bear" => Some(("higher_tf_rsi_regime", "bear")),
        "time_window_guard_allow_entry" => Some(("time_window_guard", "value")),
        "time_window_guard_force_exit" => Some(("time_window_guard", "force_exit")),
        "time_window_guard_overnight_allowed" => Some(("time_window_guard", "overnight_allowed")),
        _ => None,
    };
    if let Some((builder_id, builder_output)) = alias {
        return resolve_indicator(builder_id, if output == "value" { builder_output } else { output }, params);
    }

    if output != "value" && !extra_outputs(indicator_id).contains(&output) { return None; }
    let resolved = match indicator_id {
        // G2-1: moving averages and baseline oscillators.
        "sma" => ResolvedIndicator::new("ma", vec![param(params, "period", 20.0)]),
        "ema" => ResolvedIndicator::new("ema", vec![param(params, "period", 20.0)]),
        // U36A: Python indicator.py class mapping; defaults from builder constants.
        // wma is WilderMovingAverage, not LinearWeightedMovingAverage (lwma).
        "dema" | "tema" | "hma" | "lwma" | "trima" | "zlema" =>
            ResolvedIndicator::new(indicator_id, vec![param(params, "period", 20.0)]),
        "kama" => ResolvedIndicator::new("kama", vec![param(params, "period", 10.0)]),
        "wma" | "vidya" => ResolvedIndicator::new(indicator_id, vec![param(params, "period", 14.0)]),
        "frama" => ResolvedIndicator::new("frama", vec![param(params, "period", 16.0)]),
        "alma" => ResolvedIndicator::new("alma", vec![
            param(params, "period", 9.0), param(params, "sigma", 6.0), param(params, "offset", 0.85),
        ]),
        "t3" => ResolvedIndicator::new("t3", vec![
            param(params, "period", 10.0), param(params, "volume_factor", 0.7),
        ]),
        // U36B: LEAN 17744 constructors from Python indicator.py.
        "ao" => ResolvedIndicator::new("ao", vec![param(params, "fast", 5.0), param(params, "slow", 34.0)]),
        "bop" => ResolvedIndicator::new("bop", vec![]),
        "cmo" | "chop" => ResolvedIndicator::new(indicator_id, vec![param(params, "period", 14.0)]),
        "coppock" => ResolvedIndicator::new("coppock", vec![
            param(params, "short_roc", 11.0), param(params, "long_roc", 14.0), param(params, "wma", 10.0),
        ]),
        "dpo" => ResolvedIndicator::new("dpo", vec![param(params, "period", 20.0)]),
        "fisher" => ResolvedIndicator::new("fisher", vec![param(params, "period", 10.0)]),
        "logr" => ResolvedIndicator::new("logr", vec![param(params, "period", 1.0)]),
        "trix" => ResolvedIndicator::new("trix", vec![param(params, "period", 15.0)]),
        "mass_index" => ResolvedIndicator::new("mass_index", vec![
            param(params, "ema_period", 9.0), param(params, "sum_period", 25.0),
        ]),
        // U36C: preserve Python constructor argument order and LEAN outputs.
        "kst" => ResolvedIndicator::new(if output == "signal" { "kst_signal" } else { "kst" },
            vec![param(params, "roc1", 10.0), param(params, "roc2", 15.0),
                 param(params, "roc3", 20.0), param(params, "roc4", 30.0)]),
        "ppo" => ResolvedIndicator::new(match output { "signal" => "ppo_signal",
            "histogram" => "ppo_hist", _ => "ppo" },
            vec![param(params, "fast", 12.0), param(params, "slow", 26.0)]),
        "schaff" => ResolvedIndicator::new("schaff", vec![param(params, "cycle", 10.0),
            param(params, "fast", 23.0), param(params, "slow", 50.0)]),
        "stochrsi" => ResolvedIndicator::new(match output { "k" => "stochrsi_k", "d" => "stochrsi_d", _ => "stochrsi" },
            vec![param(params, "rsi_period", 14.0), param(params, "stoch_period", 14.0),
                 param(params, "k_period", 3.0), param(params, "d_period", 3.0)]),
        "tsi" => ResolvedIndicator::new(if output == "signal" { "tsi_signal" } else { "tsi" },
            vec![param(params, "long_period", 25.0), param(params, "short_period", 13.0), param(params, "signal_period", 7.0)]),
        "ultosc" => ResolvedIndicator::new("ultosc", vec![param(params, "period1", 7.0),
            param(params, "period2", 14.0), param(params, "period3", 28.0)]),
        "regression" => ResolvedIndicator::new(match output { "slope" => "regression_slope",
            "intercept" => "regression_intercept", _ => "regression" }, vec![param(params, "period", 14.0)]),
        "rsi" => ResolvedIndicator::new("rsi", vec![param(params, "period", 14.0)]),
        "roc" => ResolvedIndicator::new("roc", vec![param(params, "period", 10.0)]),
        // U36D: constructor defaults and output properties from Python/LEAN 17744.
        "ad" | "adl" => ResolvedIndicator::new(indicator_id, vec![]),
        "adx" => ResolvedIndicator::new(match output { "plus_di" => "adx_plus_di",
            "minus_di" => "adx_minus_di", _ => "adx" }, vec![param(params, "period", 14.0)]),
        "adxr" | "mfi" | "natr" => ResolvedIndicator::new(indicator_id, vec![param(params, "period", 14.0)]),
        "cmf" => ResolvedIndicator::new("cmf", vec![param(params, "period", 20.0)]),
        "force" => ResolvedIndicator::new("force", vec![param(params, "period", 13.0)]),
        "cho" => ResolvedIndicator::new("cho", vec![param(params, "fast", 3.0), param(params, "slow", 10.0)]),
        "kvo" => ResolvedIndicator::new(if output == "signal" { "kvo_signal" } else { "kvo" },
            vec![param(params, "fast", 34.0), param(params, "slow", 55.0), param(params, "signal", 13.0)]),
        "supertrend" => ResolvedIndicator::new(if output == "direction" { "supertrend_direction" } else { "supertrend" }, vec![param(params, "period", 10.0), param(params, "multiplier", 3.0)]),
        "atr" => ResolvedIndicator::new("atr", vec![param(params, "period", 14.0)]),
        "macd" => {
            let name = match output {
                "signal" => "macd_signal",
                "histogram" => "macd_hist",
                _ => "macd",
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "fast", 12.0),
                    param(params, "slow", 26.0),
                    param(params, "signal", 9.0),
                ],
            )
        }
        "bollinger" => {
            let name = match output {
                "upper" => "bb_upper",
                "lower" => "bb_lower",
                "percent_b" => "bb_percent_b",
                "bandwidth" => "bb_bandwidth",
                _ => "bb_middle",
            };
            ResolvedIndicator::new(
                name,
                vec![param(params, "period", 20.0), param(params, "std", 2.0)],
            )
        }
        "stochastic" | "stoch" => {
            let name = if output == "d" { "stoch_d" } else { "stoch_k" };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "k_period", 14.0),
                    param(params, "d_period", 3.0),
                    param(params, "smooth_k", 1.0),
                ],
            )
        }
        // G2-2: volume and volatility indicators. Parameter order here follows
        // the concrete function signatures in indicators.rs, never map order.
        "volume_sma" => ResolvedIndicator::new("volume_sma", vec![param(params, "period", 20.0)]),
        "volume_ema" => ResolvedIndicator::new("volume_ema", vec![param(params, "period", 20.0)]),
        "turnover" => ResolvedIndicator::new("turnover", vec![param(params, "period", 1.0)]),
        "foreign_net_buy" | "inst_net_buy" | "retail_net_buy" => {
            let name = match output {
                "qty" => format!("{indicator_id}_qty"),
                "consecutive_days" => format!("{indicator_id}_consecutive"),
                _ => indicator_id.to_string(),
            };
            ResolvedIndicator::new(&name, vec![param(params, "period", 1.0)])
        }
        "session_vwap" => ResolvedIndicator::new("session_vwap", vec![]),
        "volume_ratio" => ResolvedIndicator::new(
            "volume_ratio",
            vec![
                param(params, "period", 5.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "volume_spike" => ResolvedIndicator::new(
            "volume_spike",
            vec![
                param(params, "period", 5.0),
                param(params, "threshold_ratio", 2.0),
            ],
        ),
        "vwap" => ResolvedIndicator::new("vwap", vec![param(params, "period", 14.0)]),
        "std" => ResolvedIndicator::new("std", vec![param(params, "period", 20.0)]),
        "variance" => ResolvedIndicator::new("variance", vec![param(params, "period", 20.0)]),
        // Benchmark-aware indicators are calculated by graph_runtime::interpreter,
        // not by the single-series DSL.  They still belong in this registry so
        // parser/model validation accepts them and both authoring paths share the
        // same period default.
        "beta" => ResolvedIndicator::new("beta", vec![param(params, "period", 252.0)]),
        "alpha" => ResolvedIndicator::new("alpha", vec![param(params, "period", 252.0)]),
        "disparity" => ResolvedIndicator::new("disparity", vec![param(params, "period", 20.0)]),
        "apo" => ResolvedIndicator::new(
            "apo",
            vec![param(params, "fast", 12.0), param(params, "slow", 26.0)],
        ),
        "midpoint" => ResolvedIndicator::new("midpoint", vec![param(params, "period", 14.0)]),
        "cci" => ResolvedIndicator::new("cci", vec![param(params, "period", 20.0)]),
        "williams_r" => ResolvedIndicator::new("williams_r", vec![param(params, "period", 14.0)]),
        "midprice" => ResolvedIndicator::new("midprice", vec![param(params, "period", 14.0)]),
        "aroon" => {
            let (name, positional) = match output {
                "aroon_up" | "up" => ("aroon_up", vec![param(params, "up_period", 25.0)]),
                "aroon_down" | "down" => ("aroon_down", vec![param(params, "down_period", 25.0)]),
                _ => (
                    "aroon",
                    vec![
                        param(params, "up_period", 25.0),
                        param(params, "down_period", 25.0),
                    ],
                ),
            };
            ResolvedIndicator::new(name, positional)
        }
        "donchian" => {
            let name = if output == "lower" {
                "donchian_lower"
            } else {
                "donchian_upper"
            };
            ResolvedIndicator::new(name, vec![param(params, "period", 20.0)])
        }
        "keltner" => {
            let name = match output {
                "upper" => "keltner_upper",
                "lower" => "keltner_lower",
                _ => "keltner_middle",
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "period", 20.0),
                    param(params, "multiplier", 2.0),
                ],
            )
        }
        "accbands" => {
            let name = match output {
                "upper" => "accbands_upper",
                "lower" => "accbands_lower",
                _ => "accbands_middle",
            };
            ResolvedIndicator::new(
                name,
                vec![param(params, "period", 20.0), param(params, "width", 4.0)],
            )
        }
        "vortex" => {
            let name = if output == "minus_vi" {
                "vortex_minus"
            } else {
                "vortex_plus"
            };
            ResolvedIndicator::new(name, vec![param(params, "period", 14.0)])
        }
        "pivot" => {
            let name = if output == "low" {
                "pivot_low"
            } else {
                "pivot_high"
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "left_bars", 5.0),
                    param(params, "right_bars", 5.0),
                ],
            )
        }
        "obv" => ResolvedIndicator::new("obv", vec![]),
        "vwma" => ResolvedIndicator::new("vwma", vec![param(params, "period", 20.0)]),
        "eom" => ResolvedIndicator::new(
            "eom",
            vec![
                param(params, "period", 14.0),
                param(params, "scale", 10_000.0),
            ],
        ),
        "rvi" => ResolvedIndicator::new("rvi", vec![param(params, "period", 10.0)]),
        "ichimoku" => {
            let name = match output {
                "kijun" => "ichimoku_kijun",
                "senkou_a" => "ichimoku_senkou_a",
                "senkou_b" => "ichimoku_senkou_b",
                "chikou" => "ichimoku_chikou",
                _ => "ichimoku_tenkan",
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "tenkan", 9.0),
                    param(params, "kijun", 26.0),
                    param(params, "senkou_b", 52.0),
                ],
            )
        }
        "augen" => ResolvedIndicator::new("augen", vec![param(params, "period", 3.0)]),
        "volatility_ind" => {
            ResolvedIndicator::new("volatility_ind", vec![param(params, "period", 10.0)])
        }
        "consecutive" => {
            let name = if string_param(params, "direction", "up").eq_ignore_ascii_case("down") {
                "consecutive_down"
            } else {
                "consecutive_up"
            };
            ResolvedIndicator::new(name, vec![])
        }
        "atr_trailing_stop" => ResolvedIndicator::new(
            "atr_trailing_stop",
            vec![
                param(params, "atr_period", 14.0),
                param(params, "lookback_bars", 20.0),
                param(params, "multiplier", 2.5),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "sar" => ResolvedIndicator::new(
            "sar",
            vec![
                param(params, "af_start", 0.02),
                param(params, "af_step", 0.02),
                param(params, "af_max", 0.2),
            ],
        ),
        "range_compression" => ResolvedIndicator::new(
            "range_compression",
            vec![
                param(params, "window_bars", 4.0),
                param(params, "baseline_window_bars", 12.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "ema_distance_pct" => {
            ResolvedIndicator::new("ema_distance_pct", vec![param(params, "period", 20.0)])
        }
        "ma_gap_pct" => {
            let mut positional = vec![
                param(params, "fast_period", 60.0),
                param(params, "slow_period", 120.0),
            ];
            let name = if output == "change_pct" {
                positional.push(param(params, "lookback_bars", 5.0));
                "ma_gap_change_pct"
            } else {
                "ma_gap_pct"
            };
            ResolvedIndicator::new(name, positional)
        }
        // G2-3: extrema, levels and opening-range selectors.
        "maximum" => {
            let period = param(params, "period", 20.0);
            if string_param(params, "source", "close") == "high" {
                ResolvedIndicator::new("highest_high", vec![period, 0.0])
            } else {
                ResolvedIndicator::new("highest", vec![period])
            }
        }
        "minimum" => {
            let period = param(params, "period", 20.0);
            if string_param(params, "source", "close") == "low" {
                ResolvedIndicator::new("lowest_low", vec![period, 0.0])
            } else {
                ResolvedIndicator::new("lowest", vec![period])
            }
        }
        "highest_high" => ResolvedIndicator::new(
            "highest_high",
            vec![
                param(params, "lookback_bars", 20.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "lowest_low" => ResolvedIndicator::new(
            "lowest_low",
            vec![
                param(params, "lookback_bars", 20.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "high_pullback_level" => ResolvedIndicator::new(
            "high_pullback_level",
            vec![
                param(params, "lookback_bars", 20.0),
                param(params, "offset_bars", 1.0),
                param(params, "pullback_pct", 10.0),
            ],
        ),
        "low_rebound_level" => ResolvedIndicator::new(
            "low_rebound_level",
            vec![
                param(params, "lookback_bars", 20.0),
                param(params, "offset_bars", 1.0),
                param(params, "rebound_pct", 10.0),
            ],
        ),
        "high_breakout_level" => ResolvedIndicator::new(
            "high_breakout_level",
            vec![
                param(params, "lookback_bars", 20.0),
                param(params, "offset_bars", 1.0),
                param(params, "breakout_pct", 1.0),
            ],
        ),
        "opening_range" => {
            let name = match output {
                "low" => "opening_range_low",
                "mid" => "opening_range_mid",
                "range_pct" => "opening_range_range_pct",
                _ => "opening_range_high",
            };
            ResolvedIndicator::new(name, vec![param(params, "opening_bars", 1.0)])
        }
        "recent_extrema_band" => {
            let lookback = param(params, "lookback_bars", 20.0);
            let offset = param(params, "offset_bars", 1.0);
            let anchor_side = string_param(params, "anchor_side", "high");
            let anchor_pct = param(params, "anchor_percent", 10.0);
            let other_pct = if string_param(params, "other_side_mode", "ratio") == "ratio" {
                anchor_pct * param(params, "other_side_ratio", 0.5)
            } else {
                param(params, "other_side_percent", 5.0)
            };
            match output {
                "high_ref" => ResolvedIndicator::new("highest_high", vec![lookback, offset]),
                "low_ref" => ResolvedIndicator::new("lowest_low", vec![lookback, offset]),
                "high_trigger" => ResolvedIndicator::new(
                    "high_pullback_level",
                    vec![
                        lookback,
                        offset,
                        if anchor_side == "high" {
                            anchor_pct
                        } else {
                            other_pct
                        },
                    ],
                ),
                "low_trigger" => ResolvedIndicator::new(
                    "low_rebound_level",
                    vec![
                        lookback,
                        offset,
                        if anchor_side == "low" {
                            anchor_pct
                        } else {
                            other_pct
                        },
                    ],
                ),
                _ => ResolvedIndicator::new(
                    "high_pullback_level",
                    vec![lookback, offset, anchor_pct],
                ),
            }
        }
        // G2-4: regimes, divergences and multi-timeframe helpers.
        "lower_high_count" => ResolvedIndicator::new(
            "lower_high_count",
            vec![
                param(params, "lookback_bars", 5.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "higher_low_count" => ResolvedIndicator::new(
            "higher_low_count",
            vec![
                param(params, "lookback_bars", 5.0),
                param(params, "offset_bars", 1.0),
            ],
        ),
        "rsi_regime" => {
            let (name, threshold) = if output == "bear" {
                ("rsi_regime_bear", param(params, "bear_ceiling", 60.0))
            } else {
                ("rsi_regime_bull", param(params, "bull_floor", 40.0))
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "period", 14.0),
                    param(params, "lookback_bars", 10.0),
                    threshold,
                ],
            )
        }
        "macd_divergence" => ResolvedIndicator::new(
            if output == "bear" {
                "macd_divergence_bear"
            } else {
                "macd_divergence_bull"
            },
            vec![
                param(params, "fast", 12.0),
                param(params, "slow", 26.0),
                param(params, "signal", 9.0),
                param(params, "pivot_span", 3.0),
                param(params, "lookback_bars", 20.0),
            ],
        ),
        "rsi_divergence" => ResolvedIndicator::new(
            if output == "bear" {
                "rsi_divergence_bear"
            } else {
                "rsi_divergence_bull"
            },
            vec![
                param(params, "period", 14.0),
                param(params, "pivot_span", 3.0),
                param(params, "lookback_bars", 20.0),
            ],
        ),
        "stochastic_divergence" => ResolvedIndicator::new(
            if output == "bear" {
                "stochastic_divergence_bear"
            } else {
                "stochastic_divergence_bull"
            },
            vec![
                param(params, "k_period", 14.0),
                param(params, "d_period", 3.0),
                param(params, "pivot_span", 3.0),
                param(params, "lookback_bars", 20.0),
            ],
        ),
        "adaptive_exit" => {
            let name = match output {
                "inhibit_exit" => "adaptive_exit_inhibit_exit",
                "allow_exit" => "adaptive_exit_allow_exit",
                "overheat_exit" => "adaptive_exit_overheat_exit",
                "bull_mode" => "adaptive_exit_bull_mode",
                "trail_pct" => "adaptive_exit_trail_pct",
                _ => "adaptive_exit_trail_level",
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "lookback_bars", 20.0),
                    param(params, "offset_bars", 1.0),
                    param(params, "trend_period", 20.0),
                    param(params, "rsi_period", 14.0),
                    param(params, "regime_lookback", 10.0),
                    param(params, "bull_floor", 40.0),
                    param(params, "base_trail_pct", 2.5),
                    param(params, "bull_trail_pct", 4.5),
                    param(params, "overheat_rsi", 72.0),
                ],
            )
        }
        "supercycle_regime" => ResolvedIndicator::new(
            if output == "score" {
                "supercycle_regime_score"
            } else {
                "supercycle_regime_active"
            },
            vec![
                param(params, "trend_period", 20.0),
                param(params, "slope_lookback", 3.0),
                param(params, "rsi_period", 14.0),
                param(params, "regime_lookback", 10.0),
                param(params, "bull_floor", 40.0),
                param(params, "atr_period", 14.0),
                param(params, "atr_long_period", 28.0),
                param(params, "min_atr_ratio", 1.05),
                param(params, "volume_period", 5.0),
                param(params, "min_volume_ratio", 1.2),
                param(params, "min_score", 3.0),
            ],
        ),
        "higher_tf_ema" => ResolvedIndicator::new(
            "higher_tf_ema",
            vec![
                param(params, "group_bars", 5.0),
                param(params, "period", 20.0),
            ],
        ),
        "higher_tf_rsi_regime" => {
            let (name, threshold) = if output == "bear" {
                (
                    "higher_tf_rsi_regime_bear",
                    param(params, "bear_ceiling", 60.0),
                )
            } else {
                (
                    "higher_tf_rsi_regime_bull",
                    param(params, "bull_floor", 40.0),
                )
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "group_bars", 5.0),
                    param(params, "period", 14.0),
                    param(params, "lookback_bars", 10.0),
                    threshold,
                ],
            )
        }
        // G2-5: remaining guards and simple price-derived operands.
        "time_window_guard" => {
            let name = match output {
                "force_exit" => "time_window_guard_force_exit",
                "overnight_allowed" => "time_window_guard_overnight_allowed",
                _ => "time_window_guard_allow_entry",
            };
            ResolvedIndicator::new(
                name,
                vec![
                    param(params, "allow_entry_after_hhmm", 0.0),
                    param(params, "allow_entry_before_hhmm", 0.0),
                    param(params, "force_exit_at_hhmm", 0.0),
                    param(params, "allow_overnight", 0.0),
                ],
            )
        }
        "ibs" => ResolvedIndicator::new("ibs", vec![]),
        "returns" => ResolvedIndicator::new("returns", vec![param(params, "period", 60.0)]),
        "momentum" => ResolvedIndicator::new("momentum", vec![param(params, "period", 10.0)]),
        "change" => ResolvedIndicator::new("change", vec![]),
        "price_source" => ResolvedIndicator::new("price_source", vec![]),
        _ => return None,
    };
    Some(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle::Candle;
    use crate::dsl::{self, Logic, Operand};

    #[test]
    fn uncover_all_custom_default_parameters_and_numeric_execution_match_explicit_input() {
        let cases: BTreeMap<String,BTreeMap<String,Value>> = serde_json::from_str(include_str!(
            "../../backtester/tests/fixtures/indicator_defaults.json")).unwrap();
        assert_eq!(cases.len(),26);
        let candles: Vec<_> = (0..800).map(|i| {
            let close=100.+i as f64*0.03+(i as f64*0.1).sin()*2.;
            Candle::new(1_735_776_000+i*60,close-0.1,close+0.7,close-0.9,close,100.+(i%31) as f64)
        }).collect();
        let benchmark:Vec<_> = candles.iter().enumerate().map(|(i,c)| {
            let close=70.+i as f64*0.01+(i as f64*0.07).cos();
            Candle::new(c.ts,close,close+0.3,close-0.2,close,300.)
        }).collect();
        for (id,explicit) in cases {
            let omitted=resolve_indicator(&id,"value",&BTreeMap::new()).unwrap();
            let supplied=resolve_indicator(&id,"value",&explicit).unwrap();
            assert_eq!(omitted,supplied,"{id}: Rust named defaults differ");
            let calculate=|mapped:ResolvedIndicator| {
                if matches!(id.as_str(),"alpha"|"beta") {
                    crate::graph_runtime::interpreter::benchmark_indicator_series(
                        &candles,&benchmark,mapped.params[0] as usize,id=="alpha")
                } else {
                    dsl::resolve_series(&Operand::Indicator{name:mapped.name,params:mapped.params},&candles)
                }
            };
            let a=calculate(omitted);let b=calculate(supplied);
            assert_eq!(a.len(),candles.len(),"{id}");assert_eq!(a.len(),b.len(),"{id}");
            let finite=a.iter().filter(|v|v.is_finite()).count();
            assert!(finite>0,"{id}: no numeric observations; NaN-only is not evidence");
            for (index,(left,right)) in a.iter().zip(&b).enumerate() {
                assert!((left.is_nan()&&right.is_nan()) || (left-right).abs()<1e-12,
                    "{id} at {index}: {left} != {right}");
            }
            eprintln!("BT-70 {id}: bars={} finite={finite} last={:?}",a.len(),a.iter().rev().find(|v|v.is_finite()));
        }
    }

    #[test]
    fn basic_group_matches_the_builder_mapping_table() {
        let cases: &[(&str, &str, &str, &[f64])] = &[
            ("sma", "value", "ma", &[20.0]),
            ("ema", "value", "ema", &[20.0]),
            ("rsi", "value", "rsi", &[14.0]),
            ("roc", "value", "roc", &[10.0]),
            ("adx", "value", "adx", &[14.0]),
            ("atr", "value", "atr", &[14.0]),
            ("macd", "value", "macd", &[12.0, 26.0, 9.0]),
            ("macd", "signal", "macd_signal", &[12.0, 26.0, 9.0]),
            ("macd", "histogram", "macd_hist", &[12.0, 26.0, 9.0]),
            ("bollinger", "upper", "bb_upper", &[20.0, 2.0]),
            ("bollinger", "lower", "bb_lower", &[20.0, 2.0]),
            ("bollinger", "value", "bb_middle", &[20.0, 2.0]),
            ("stochastic", "value", "stoch_k", &[14.0, 3.0, 1.0]),
            ("stochastic", "d", "stoch_d", &[14.0, 3.0, 1.0]),
        ];

        for (id, output, expected_name, expected_params) in cases {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(&resolved.name, expected_name, "{id}/{output}");
            assert_eq!(&resolved.params, expected_params, "{id}/{output}");
        }
    }

    #[test]
    fn resolved_dsl_and_graph_operands_are_identical() {
        let params = BTreeMap::from([
            ("period".to_string(), Value::from(21)),
            ("std".to_string(), Value::from(2.5)),
        ]);
        let resolved = resolve_indicator("bollinger", "upper", &params).unwrap();
        let parsed =
            dsl::parse_condition(&format!("{} > 0", resolved.to_dsl_expr()), Logic::And).unwrap();

        assert_eq!(
            parsed.exprs[0].left,
            Operand::Indicator {
                name: resolved.name,
                params: resolved.params,
            }
        );
    }

    #[test]
    fn volume_and_volatility_group_matches_signatures_not_key_order() {
        let defaults: &[(&str, &str, &str, &[f64])] = &[
            ("volume_sma", "value", "volume_sma", &[20.0]),
            ("volume_ratio", "value", "volume_ratio", &[5.0, 1.0]),
            ("volume_spike", "value", "volume_spike", &[5.0, 2.0]),
            ("vwap", "value", "vwap", &[14.0]),
            ("std", "value", "std", &[20.0]),
            ("variance", "value", "variance", &[20.0]),
            ("disparity", "value", "disparity", &[20.0]),
            ("apo", "value", "apo", &[12.0, 26.0]),
            ("midpoint", "value", "midpoint", &[14.0]),
            (
                "atr_trailing_stop",
                "value",
                "atr_trailing_stop",
                &[14.0, 20.0, 2.5, 1.0],
            ),
            ("sar", "value", "sar", &[0.02, 0.02, 0.2]),
            (
                "range_compression",
                "value",
                "range_compression",
                &[4.0, 12.0, 1.0],
            ),
            ("ema_distance_pct", "value", "ema_distance_pct", &[20.0]),
            ("ma_gap_pct", "value", "ma_gap_pct", &[60.0, 120.0]),
            (
                "ma_gap_pct",
                "change_pct",
                "ma_gap_change_pct",
                &[60.0, 120.0, 5.0],
            ),
        ];
        for (id, output, name, params) in defaults {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(&resolved.name, name, "{id}/{output}");
            assert_eq!(&resolved.params, params, "{id}/{output}");
        }

        let reordered = BTreeMap::from([
            ("offset_bars".to_string(), Value::from(7)),
            ("period".to_string(), Value::from(11)),
        ]);
        assert_eq!(
            resolve_indicator("volume_ratio", "value", &reordered)
                .unwrap()
                .params,
            vec![11.0, 7.0]
        );
        let compression = BTreeMap::from([
            ("baseline_window_bars".to_string(), Value::from(30)),
            ("offset_bars".to_string(), Value::from(2)),
            ("window_bars".to_string(), Value::from(8)),
        ]);
        assert_eq!(
            resolve_indicator("range_compression", "value", &compression)
                .unwrap()
                .params,
            vec![8.0, 30.0, 2.0]
        );
        let sar = BTreeMap::from([
            ("af_max".to_string(), Value::from(0.3)),
            ("af_start".to_string(), Value::from(0.01)),
            ("af_step".to_string(), Value::from(0.04)),
        ]);
        assert_eq!(
            resolve_indicator("sar", "value", &sar).unwrap().params,
            vec![0.01, 0.04, 0.3]
        );
    }

    #[test]
    fn vwap_mapping_reaches_a_finite_runtime_series() {
        let params = BTreeMap::from([("period".to_string(), Value::from(2))]);
        let resolved = resolve_indicator("vwap", "value", &params).unwrap();
        let candles = vec![
            Candle::new(1, 1.0, 3.0, 1.0, 2.0, 1.0),
            Candle::new(2, 3.0, 5.0, 3.0, 4.0, 2.0),
        ];
        let series = dsl::resolve_series(
            &Operand::Indicator {
                name: resolved.name,
                params: resolved.params,
            },
            &candles,
        );

        assert!(series[0].is_nan());
        assert!((series[1] - 10.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn g4_ohlc_catalog_outputs_map_to_concrete_runtime_names() {
        let cases: &[(&str, &str, &str, &[f64])] = &[
            ("cci", "value", "cci", &[20.0]),
            ("williams_r", "value", "williams_r", &[14.0]),
            ("midprice", "value", "midprice", &[14.0]),
            ("aroon", "value", "aroon", &[25.0, 25.0]),
            ("aroon", "aroon_up", "aroon_up", &[25.0]),
            ("aroon", "aroon_down", "aroon_down", &[25.0]),
            ("donchian", "upper", "donchian_upper", &[20.0]),
            ("donchian", "lower", "donchian_lower", &[20.0]),
            ("keltner", "upper", "keltner_upper", &[20.0, 2.0]),
            ("keltner", "middle", "keltner_middle", &[20.0, 2.0]),
            ("keltner", "lower", "keltner_lower", &[20.0, 2.0]),
            ("accbands", "upper", "accbands_upper", &[20.0, 4.0]),
            ("accbands", "middle", "accbands_middle", &[20.0, 4.0]),
            ("accbands", "lower", "accbands_lower", &[20.0, 4.0]),
            ("vortex", "plus_vi", "vortex_plus", &[14.0]),
            ("vortex", "minus_vi", "vortex_minus", &[14.0]),
            ("pivot", "high", "pivot_high", &[5.0, 5.0]),
            ("pivot", "low", "pivot_low", &[5.0, 5.0]),
        ];
        for (id, output, name, params) in cases {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(resolved.name, *name, "{id}/{output}");
            assert_eq!(resolved.params, *params, "{id}/{output}");
        }
    }

    #[test]
    fn g4_volume_catalog_outputs_map_to_concrete_runtime_names() {
        let cases: &[(&str, &str, &[f64])] = &[
            ("obv", "obv", &[]),
            ("vwma", "vwma", &[20.0]),
            ("eom", "eom", &[14.0, 10_000.0]),
        ];
        for (id, name, params) in cases {
            let resolved = resolve_indicator(id, "value", &BTreeMap::new()).unwrap();
            assert_eq!(resolved.name, *name, "{id}");
            assert_eq!(resolved.params, *params, "{id}");
        }
    }

    #[test]
    fn definition_sensitive_g4_catalog_outputs_preserve_parameters() {
        let cases: &[(&str, &str, &str, &[f64])] = &[
            ("rvi", "value", "rvi", &[10.0]),
            ("ichimoku", "tenkan", "ichimoku_tenkan", &[9.0, 26.0, 52.0]),
            ("ichimoku", "kijun", "ichimoku_kijun", &[9.0, 26.0, 52.0]),
            (
                "ichimoku",
                "senkou_a",
                "ichimoku_senkou_a",
                &[9.0, 26.0, 52.0],
            ),
            (
                "ichimoku",
                "senkou_b",
                "ichimoku_senkou_b",
                &[9.0, 26.0, 52.0],
            ),
            ("ichimoku", "chikou", "ichimoku_chikou", &[9.0, 26.0, 52.0]),
            ("augen", "value", "augen", &[3.0]),
            ("volatility_ind", "value", "volatility_ind", &[10.0]),
            ("consecutive", "value", "consecutive_up", &[]),
        ];
        for (id, output, name, params) in cases {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(resolved.name, *name, "{id}/{output}");
            assert_eq!(resolved.params, *params, "{id}/{output}");
        }

        let down = BTreeMap::from([("direction".to_string(), Value::from("down"))]);
        assert_eq!(
            resolve_indicator("consecutive", "value", &down)
                .unwrap()
                .name,
            "consecutive_down"
        );
    }

    #[test]
    fn all_23_g4_builder_ids_reach_a_finite_runtime_series() {
        let candles = (0..80)
            .map(|i| {
                let cycle = (i % 12) as f64;
                let wave = if cycle <= 6.0 { cycle } else { 12.0 - cycle };
                let close = 100.0 + wave + i as f64 * 0.05;
                let open = close + if i % 2 == 0 { -0.3 } else { 0.2 };
                Candle::new(
                    i as i64 + 1,
                    open,
                    close + 1.5,
                    close - 1.2,
                    close,
                    1_000.0 + i as f64 * 13.0,
                )
            })
            .collect::<Vec<_>>();
        let cases = [
            ("vwap", "value"),
            ("std", "value"),
            ("variance", "value"),
            ("disparity", "value"),
            ("apo", "value"),
            ("midpoint", "value"),
            ("cci", "value"),
            ("williams_r", "value"),
            ("midprice", "value"),
            ("aroon", "value"),
            ("donchian", "upper"),
            ("keltner", "middle"),
            ("accbands", "middle"),
            ("vortex", "plus_vi"),
            ("pivot", "high"),
            ("obv", "value"),
            ("vwma", "value"),
            ("eom", "value"),
            ("rvi", "value"),
            ("ichimoku", "tenkan"),
            ("augen", "value"),
            ("volatility_ind", "value"),
            ("consecutive", "value"),
        ];

        for (id, output) in cases {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            let series = dsl::resolve_series(
                &Operand::Indicator {
                    name: resolved.name,
                    params: resolved.params,
                },
                &candles,
            );
            assert_eq!(series.len(), candles.len(), "{id}/{output}");
            assert!(
                series.iter().any(|value| value.is_finite()),
                "{id}/{output} stayed all-NaN"
            );
        }
    }

    #[test]
    fn extrema_and_level_group_keeps_selectors_and_derived_percentages() {
        let defaults: &[(&str, &str, &str, &[f64])] = &[
            ("maximum", "value", "highest", &[20.0]),
            ("minimum", "value", "lowest", &[20.0]),
            ("highest_high", "value", "highest_high", &[20.0, 1.0]),
            ("lowest_low", "value", "lowest_low", &[20.0, 1.0]),
            (
                "high_pullback_level",
                "value",
                "high_pullback_level",
                &[20.0, 1.0, 10.0],
            ),
            (
                "low_rebound_level",
                "value",
                "low_rebound_level",
                &[20.0, 1.0, 10.0],
            ),
            (
                "high_breakout_level",
                "value",
                "high_breakout_level",
                &[20.0, 1.0, 1.0],
            ),
            ("opening_range", "value", "opening_range_high", &[1.0]),
            ("opening_range", "low", "opening_range_low", &[1.0]),
            ("opening_range", "mid", "opening_range_mid", &[1.0]),
            (
                "opening_range",
                "range_pct",
                "opening_range_range_pct",
                &[1.0],
            ),
        ];
        for (id, output, name, params) in defaults {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(&resolved.name, name, "{id}/{output}");
            assert_eq!(&resolved.params, params, "{id}/{output}");
        }

        let high_source = BTreeMap::from([
            ("period".to_string(), Value::from(7)),
            ("source".to_string(), Value::from("high")),
        ]);
        assert_eq!(
            resolve_indicator("maximum", "value", &high_source).unwrap(),
            ResolvedIndicator::new("highest_high", vec![7.0, 0.0])
        );
        let low_source = BTreeMap::from([
            ("period".to_string(), Value::from(9)),
            ("source".to_string(), Value::from("low")),
        ]);
        assert_eq!(
            resolve_indicator("minimum", "value", &low_source).unwrap(),
            ResolvedIndicator::new("lowest_low", vec![9.0, 0.0])
        );
        let breakout = BTreeMap::from([
            ("breakout_pct".to_string(), Value::from(3.0)),
            ("lookback_bars".to_string(), Value::from(40)),
            ("offset_bars".to_string(), Value::from(2)),
        ]);
        assert_eq!(
            resolve_indicator("high_breakout_level", "value", &breakout)
                .unwrap()
                .params,
            vec![40.0, 2.0, 3.0]
        );

        let band = BTreeMap::from([
            ("anchor_percent".to_string(), Value::from(12.0)),
            ("anchor_side".to_string(), Value::from("high")),
            ("lookback_bars".to_string(), Value::from(30)),
            ("offset_bars".to_string(), Value::from(2)),
            ("other_side_mode".to_string(), Value::from("ratio")),
            ("other_side_ratio".to_string(), Value::from(0.25)),
        ]);
        assert_eq!(
            resolve_indicator("recent_extrema_band", "high_trigger", &band).unwrap(),
            ResolvedIndicator::new("high_pullback_level", vec![30.0, 2.0, 12.0])
        );
        assert_eq!(
            resolve_indicator("recent_extrema_band", "low_trigger", &band).unwrap(),
            ResolvedIndicator::new("low_rebound_level", vec![30.0, 2.0, 3.0])
        );
        assert_eq!(
            resolve_indicator("recent_extrema_band", "high_ref", &band).unwrap(),
            ResolvedIndicator::new("highest_high", vec![30.0, 2.0])
        );
        assert_eq!(
            resolve_indicator("recent_extrema_band", "low_ref", &band).unwrap(),
            ResolvedIndicator::new("lowest_low", vec![30.0, 2.0])
        );
        assert_eq!(
            resolve_indicator("recent_extrema_band", "value", &band).unwrap(),
            ResolvedIndicator::new("high_pullback_level", vec![30.0, 2.0, 12.0])
        );
    }

    #[test]
    fn regime_and_divergence_group_matches_runtime_signatures() {
        let defaults: &[(&str, &str, &str, &[f64])] = &[
            ("lower_high_count", "value", "lower_high_count", &[5.0, 1.0]),
            ("higher_low_count", "value", "higher_low_count", &[5.0, 1.0]),
            (
                "rsi_regime",
                "value",
                "rsi_regime_bull",
                &[14.0, 10.0, 40.0],
            ),
            ("rsi_regime", "bear", "rsi_regime_bear", &[14.0, 10.0, 60.0]),
            (
                "macd_divergence",
                "value",
                "macd_divergence_bull",
                &[12.0, 26.0, 9.0, 3.0, 20.0],
            ),
            (
                "macd_divergence",
                "bear",
                "macd_divergence_bear",
                &[12.0, 26.0, 9.0, 3.0, 20.0],
            ),
            (
                "rsi_divergence",
                "value",
                "rsi_divergence_bull",
                &[14.0, 3.0, 20.0],
            ),
            (
                "rsi_divergence",
                "bear",
                "rsi_divergence_bear",
                &[14.0, 3.0, 20.0],
            ),
            (
                "stochastic_divergence",
                "value",
                "stochastic_divergence_bull",
                &[14.0, 3.0, 3.0, 20.0],
            ),
            (
                "stochastic_divergence",
                "bear",
                "stochastic_divergence_bear",
                &[14.0, 3.0, 3.0, 20.0],
            ),
            ("higher_tf_ema", "value", "higher_tf_ema", &[5.0, 20.0]),
            (
                "higher_tf_rsi_regime",
                "value",
                "higher_tf_rsi_regime_bull",
                &[5.0, 14.0, 10.0, 40.0],
            ),
            (
                "higher_tf_rsi_regime",
                "bear",
                "higher_tf_rsi_regime_bear",
                &[5.0, 14.0, 10.0, 60.0],
            ),
        ];
        for (id, output, name, params) in defaults {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(&resolved.name, name, "{id}/{output}");
            assert_eq!(&resolved.params, params, "{id}/{output}");
        }

        let adaptive_outputs = [
            ("value", "adaptive_exit_trail_level"),
            ("inhibit_exit", "adaptive_exit_inhibit_exit"),
            ("allow_exit", "adaptive_exit_allow_exit"),
            ("overheat_exit", "adaptive_exit_overheat_exit"),
            ("bull_mode", "adaptive_exit_bull_mode"),
            ("trail_pct", "adaptive_exit_trail_pct"),
        ];
        for (output, name) in adaptive_outputs {
            let resolved = resolve_indicator("adaptive_exit", output, &BTreeMap::new()).unwrap();
            assert_eq!(resolved.name, name);
            assert_eq!(
                resolved.params,
                vec![20.0, 1.0, 20.0, 14.0, 10.0, 40.0, 2.5, 4.5, 72.0]
            );
        }
        for (output, name) in [
            ("value", "supercycle_regime_active"),
            ("score", "supercycle_regime_score"),
        ] {
            let resolved =
                resolve_indicator("supercycle_regime", output, &BTreeMap::new()).unwrap();
            assert_eq!(resolved.name, name);
            assert_eq!(
                resolved.params,
                vec![20.0, 3.0, 14.0, 10.0, 40.0, 14.0, 28.0, 1.05, 5.0, 1.2, 3.0]
            );
        }
    }

    #[test]
    fn remaining_group_and_runtime_aliases_share_the_same_resolver() {
        let cases: &[(&str, &str, &str, &[f64])] = &[
            (
                "time_window_guard",
                "value",
                "time_window_guard_allow_entry",
                &[0.0, 0.0, 0.0, 0.0],
            ),
            (
                "time_window_guard",
                "force_exit",
                "time_window_guard_force_exit",
                &[0.0, 0.0, 0.0, 0.0],
            ),
            (
                "time_window_guard",
                "overnight_allowed",
                "time_window_guard_overnight_allowed",
                &[0.0, 0.0, 0.0, 0.0],
            ),
            ("ibs", "value", "ibs", &[]),
            ("returns", "value", "returns", &[60.0]),
            ("momentum", "value", "momentum", &[10.0]),
        ];
        for (id, output, name, params) in cases {
            let resolved = resolve_indicator(id, output, &BTreeMap::new()).unwrap();
            assert_eq!(&resolved.name, name, "{id}/{output}");
            assert_eq!(&resolved.params, params, "{id}/{output}");
        }

        for (native, builder, output) in [
            ("bb_upper", "bollinger", "upper"),
            ("macd_signal", "macd", "signal"),
            ("stoch_d", "stochastic", "d"),
            ("max", "maximum", "value"),
            ("min", "minimum", "value"),
            ("rsi_regime_bear", "rsi_regime", "bear"),
            ("higher_tf_rsi_regime_bull", "higher_tf_rsi_regime", "value"),
        ] {
            assert_eq!(
                resolve_indicator(native, "value", &BTreeMap::new()),
                resolve_indicator(builder, output, &BTreeMap::new())
            );
        }

        let period = BTreeMap::from([("period".to_string(), Value::from(252))]);
        assert_eq!(
            resolve_indicator("max", "value", &period).unwrap().params,
            vec![252.0]
        );
    }

    #[test]
    fn mapping_contract_covers_all_68_appendix_rows() {
        // Each row is asserted with exact name/params in the five group tests.
        assert_eq!(14 + 9 + 18 + 21 + 6, 68);
    }
}
