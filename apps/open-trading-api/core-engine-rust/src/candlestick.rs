//! LEAN 17744 (a2537513), Indicators/CandlestickPatterns, Apache-2.0.
//! Default CandleSettings only. Signals retain LEAN's sign, including neutral doji +1.
use crate::candle::Candle;
use rust_decimal::Decimal;
use std::str::FromStr;

mod two_bar;
mod three_bar;
mod multi_bar;

#[derive(Clone)]
pub(super) struct DecimalBar {
    open: Decimal,
    high: Decimal,
    low: Decimal,
    close: Decimal,
}
impl DecimalBar {
    fn from_candle(c: &Candle) -> Option<Self> {
        let decimal = |n: f64| Decimal::from_str(&n.to_string()).ok();
        Some(Self {
            open: decimal(c.open)?,
            high: decimal(c.high)?,
            low: decimal(c.low)?,
            close: decimal(c.close)?,
        })
    }
}

// U38 aliases retain the pinned implementation and readiness.
fn canonical_id(id: &str) -> &str {
    match id {
        "deliberation" => "stalled_pattern",
        "upside_tasuki_gap" | "downside_tasuki_gap" => "tasuki_gap",
        "side_by_side_white_lines" => "gap_side_by_side_white",
        "meeting_lines" => "counterattack",
        "opening_marubozu" => "belt_hold",
        _ => id,
    }
}

pub fn warmup(id: &str) -> Option<usize> {
    Some(match canonical_id(id) {
        "hammer" | "hanging_man" | "inverted_hammer" | "shooting_star" => 12,
        "doji" | "dragonfly_doji" | "gravestone_doji" | "long_legged_doji" | "marubozu"
        | "closing_marubozu" | "spinning_top" | "belt_hold" | "high_wave" | "rickshaw_man" => 11,
        _ => return two_bar::warmup(canonical_id(id)).or_else(|| three_bar::warmup(canonical_id(id))).or_else(|| multi_bar::warmup(canonical_id(id))),
    })
}

pub fn native_warmup(name: &str) -> Option<usize> {
    warmup(name.strip_prefix("candle_")?)
}

#[derive(Clone, Copy)]
enum Range {
    Body,
    HighLow,
    Shadows,
}
#[derive(Clone, Copy)]
struct Setting {
    range: Range,
    period: usize,
    factor: Decimal,
}
// CandleSettings.cs:30-40; all eleven immutable defaults, no runtime settings API.
const DEFAULTS: [Setting; 11] = [
    Setting {
        range: Range::Body,
        period: 10,
        factor: Decimal::ONE,
    },
    Setting {
        range: Range::Body,
        period: 10,
        factor: Decimal::from_parts(3, 0, 0, false, 0),
    },
    Setting {
        range: Range::Body,
        period: 10,
        factor: Decimal::ONE,
    },
    Setting {
        range: Range::HighLow,
        period: 10,
        factor: Decimal::from_parts(1, 0, 0, false, 1),
    },
    Setting {
        range: Range::Body,
        period: 0,
        factor: Decimal::ONE,
    },
    Setting {
        range: Range::Body,
        period: 0,
        factor: Decimal::TWO,
    },
    Setting {
        range: Range::Shadows,
        period: 10,
        factor: Decimal::ONE,
    },
    Setting {
        range: Range::HighLow,
        period: 10,
        factor: Decimal::from_parts(1, 0, 0, false, 1),
    },
    Setting {
        range: Range::HighLow,
        period: 5,
        factor: Decimal::from_parts(2, 0, 0, false, 1),
    },
    Setting {
        range: Range::HighLow,
        period: 5,
        factor: Decimal::from_parts(6, 0, 0, false, 1),
    },
    Setting {
        range: Range::HighLow,
        period: 5,
        factor: Decimal::from_parts(5, 0, 0, false, 2),
    },
];
const BODY: Setting = DEFAULTS[0];
const DOJI: Setting = DEFAULTS[3];
const LONG: Setting = DEFAULTS[4];
const VERY_LONG: Setting = DEFAULTS[5];
const NEAR: Setting = DEFAULTS[8];
fn body(c: &DecimalBar) -> Decimal {
    (c.close - c.open).abs()
}
fn upper(c: &DecimalBar) -> Decimal {
    c.high - c.open.max(c.close)
}
pub(super) fn color(c: &DecimalBar) -> f64 {
    if c.close >= c.open {
        1.0
    } else {
        -1.0
    }
}
pub(super) fn color_decimal(c: &DecimalBar) -> Decimal {
    if c.close >= c.open {
        Decimal::ONE
    } else {
        -Decimal::ONE
    }
}
pub(super) fn hi(c: &DecimalBar) -> Decimal {
    c.open.max(c.close)
}
pub(super) fn lo(c: &DecimalBar) -> Decimal {
    c.open.min(c.close)
}
fn lower_shadow(c: &DecimalBar) -> Decimal {
    c.open.min(c.close) - c.low
}
impl Setting {
    fn range(self, c: &DecimalBar) -> Decimal {
        match self.range {
            Range::Body => body(c),
            Range::HighLow => c.high - c.low,
            Range::Shadows => upper(c) + lower_shadow(c),
        }
    }
    // AveragePeriod excludes the current candle. Hammer/HangingMan Near ends
    // one candle earlier, exactly like their window[1] rolling totals.
    fn average(self, bars: &[DecimalBar], index: usize) -> Decimal {
        let range = if self.period == 0 {
            self.range(&bars[index])
        } else {
            bars[index - self.period..index]
                .iter()
                .map(|c| self.range(c))
                .sum::<Decimal>()
                / Decimal::from(self.period)
        };
        self.factor * range
            / if matches!(self.range, Range::Shadows) {
                Decimal::TWO
            } else {
                Decimal::ONE
            }
    }
}

/// Raw LEAN signal: zero before IsReady, then -1/0/+1. The runtime masks the
/// not-ready prefix separately so missing observations cannot trigger != 0.
pub fn signals(id: &str, bars: &[Candle]) -> Vec<f64> {
    let canonical = canonical_id(id);
    if canonical != id {
        let mut values = signals(canonical, bars);
        for value in &mut values {
            if (id == "upside_tasuki_gap" && *value < 0.0)
                || (id == "downside_tasuki_gap" && *value > 0.0)
            {
                *value = 0.0;
            }
        }
        return values;
    }
    if let Some(period) = two_bar::warmup(id) {
        return two_bar::signals(id, bars, period);
    }
    if let Some(period) = three_bar::warmup(id) {
        return three_bar::signals(id, bars, period);
    }
    if let Some(period) = multi_bar::warmup(id) {
        return multi_bar::signals(id, bars, period);
    }
    let Some(period) = warmup(id) else {
        return vec![f64::NAN; bars.len()];
    };
    let decimal_bars: Vec<_> = bars.iter().map(DecimalBar::from_candle).collect();
    let mut out = vec![0.0; bars.len()];
    for output_index in period - 1..bars.len() {
        let Some(bars) = decimal_bars[output_index + 1 - period..=output_index]
            .iter()
            .cloned()
            .collect::<Option<Vec<_>>>()
        else {
            out[output_index] = f64::NAN;
            continue;
        };
        let i = period - 1;
        let c = &bars[i];
        let b = body(c);
        let u = upper(c);
        let l = lower_shadow(c);
        let color = if c.close >= c.open { 1.0 } else { -1.0 };
        let avg = |setting: Setting| setting.average(&bars, i);
        let short = b < avg(BODY);
        let doji = b <= avg(DOJI);
        let tiny = avg(DOJI); // ShadowVeryShort has exactly the BodyDoji defaults.
        let (found, sign) = match id {
            "doji" => (doji, 1.0),
            "dragonfly_doji" => (doji && u < tiny && l > tiny, 1.0),
            "gravestone_doji" => (doji && l < tiny && u > tiny, 1.0),
            "long_legged_doji" => (doji && (l > avg(LONG) || u > avg(LONG)), 1.0),
            "hammer" => (
                short
                    && l > avg(LONG)
                    && u < tiny
                    && c.open.min(c.close) <= bars[i - 1].low + NEAR.average(&bars, i - 1),
                1.0,
            ),
            "hanging_man" => (
                short
                    && l > avg(LONG)
                    && u < tiny
                    && c.open.min(c.close) >= bars[i - 1].high - NEAR.average(&bars, i - 1),
                -1.0,
            ),
            "inverted_hammer" => (
                short
                    && u > avg(LONG)
                    && l < tiny
                    && c.open.max(c.close) < bars[i - 1].open.min(bars[i - 1].close),
                1.0,
            ),
            "shooting_star" => (
                short
                    && u > avg(LONG)
                    && l < tiny
                    && c.open.min(c.close) > bars[i - 1].open.max(bars[i - 1].close),
                -1.0,
            ),
            "marubozu" => (b > avg(BODY) && u < tiny && l < tiny, color),
            "closing_marubozu" => (
                b > avg(BODY) && if color > 0.0 { u < tiny } else { l < tiny },
                color,
            ),
            "belt_hold" => (
                b > avg(BODY) && if color > 0.0 { l < tiny } else { u < tiny },
                color,
            ),
            "spinning_top" => (short && u > b && l > b, color),
            "high_wave" => (short && u > avg(VERY_LONG) && l > avg(VERY_LONG), color),
            "rickshaw_man" => (
                doji && l > avg(LONG)
                    && u > avg(LONG)
                    && c.open.min(c.close) <= c.low + (c.high - c.low) / Decimal::TWO + avg(NEAR)
                    && c.open.max(c.close) >= c.low + (c.high - c.low) / Decimal::TWO - avg(NEAR),
                1.0,
            ),
            _ => unreachable!(),
        };
        out[output_index] = if found { sign } else { 0.0 };
    }
    out
}

pub fn series(name: &str, bars: &[Candle]) -> Vec<f64> {
    let Some(period) = native_warmup(name) else {
        return vec![f64::NAN; bars.len()];
    };
    let mut values = signals(&name[7..], bars);
    for value in values.iter_mut().take(period - 1) {
        *value = f64::NAN;
    }
    values
}

/// Lower typed pattern declarations to the existing scoped indicator/condition
/// pipeline. No independent pattern graph engine or evaluator is introduced.
pub fn lower(strategy: &crate::parser::KisStrategy) -> Result<crate::parser::KisStrategy, String> {
    use crate::parser::{CandlestickSignal, Indicator};
    let mut result = strategy.clone();
    let mut aliases = std::collections::HashSet::new();
    let indicators = result.strategy.indicators.get_or_insert_with(Vec::new);
    for pattern in strategy.strategy.candlesticks.iter().flatten() {
        if warmup(&pattern.id).is_none() {
            return Err(format!(
                "CANDLESTICK_UNSUPPORTED: {} (LEAN 17744 U10A)",
                pattern.id
            ));
        }
        let alias = if pattern.alias.is_empty() {
            &pattern.id
        } else {
            &pattern.alias
        };
        if !aliases.insert(alias.to_string())
            || indicators
                .iter()
                .any(|i| if i.alias.is_empty() { &i.id } else { &i.alias } == alias)
        {
            return Err(format!("CANDLESTICK_ALIAS_CONFLICT: {alias}"));
        }
        indicators.push(Indicator {
            id: format!("candle_{}", pattern.id),
            alias: alias.into(),
            params: Default::default(),
            name: None,
            note: None,
            output: None,
            benchmark_target: None,
        });
    }
    for group in [
        &mut result.strategy.entry,
        &mut result.strategy.trading,
        &mut result.strategy.exit,
    ]
    .into_iter()
    .flatten()
    {
        for condition in group.all_conditions_mut() {
            if let Some(alias) = condition.candlestick.take() {
                if !aliases.contains(&alias) {
                    return Err(format!("CANDLESTICK_UNKNOWN: {alias}"));
                }
                if !condition.indicator.is_empty()
                    || !condition.operator.is_empty()
                    || condition.compare_to.is_some()
                    || condition.value.is_some()
                    || condition.compare_scalar.is_some()
                    || condition.compare_operation.is_some()
                    || condition.compare_low.is_some()
                    || condition.compare_high.is_some()
                    || condition.compare_low_output.is_some()
                    || condition.compare_high_output.is_some()
                    || condition.lookback_bars.is_some()
                    || condition.slope_bars.is_some()
                {
                    return Err("CANDLESTICK_CONDITION_CONFLICT".into());
                }
                condition.indicator = alias.clone();
                if condition.candle_reference.as_deref() == Some("closed_offset") {
                    let offset = condition
                        .candle_offset_bars
                        .as_ref()
                        .and_then(serde_yaml::Value::as_u64)
                        .unwrap_or(1)
                        .max(1);
                    let scoped_alias = format!("{alias}__candle_offset_{offset}");
                    if let Some(existing) = indicators.iter().find(|i| i.alias == scoped_alias) {
                        let declared = indicators
                            .iter()
                            .find(|i| i.alias == alias)
                            .expect("declared pattern");
                        if existing.id != declared.id
                            || existing
                                .params
                                .get("offset_bars")
                                .and_then(serde_yaml::Value::as_u64)
                                != Some(offset)
                        {
                            return Err(format!("CANDLESTICK_ALIAS_CONFLICT: {scoped_alias}"));
                        }
                    } else {
                        let mut indicator = indicators
                            .iter()
                            .find(|i| i.alias == alias)
                            .expect("declared pattern")
                            .clone();
                        indicator.alias = scoped_alias.clone();
                        indicator
                            .params
                            .insert("offset_bars".into(), serde_yaml::Value::from(offset));
                        indicators.push(indicator);
                    }
                    condition.indicator = scoped_alias;
                    // Shift on the pattern's source series before timestamp alignment.
                    condition.candle_reference = Some("last_closed".into());
                    condition.candle_offset_bars = None;
                }
                condition.operator = match condition.signal.take().unwrap_or_default() {
                    CandlestickSignal::Bullish => "greater_than",
                    CandlestickSignal::Bearish => "less_than",
                    CandlestickSignal::Detected => "not_equal",
                }
                .into();
                condition.value = Some(serde_yaml::Value::from(0));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn lean17744_u10_pattern_sequences() {
        crate::candlestick::test_helpers::assert_pattern_sequences(
            serde_json::from_str(include_str!("../../../../contracts/strategy/fixtures/f07-u10a.json")).unwrap(),
            14,
        );
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;

    pub(crate) fn assert_pattern_sequences(fixture: serde_json::Value, expected_cases: usize) {
        assert_eq!(fixture["cases"].as_array().unwrap().len(), expected_cases);
        for case in fixture["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let bars: Vec<_> = case["ohlc"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Candle::new(
                        i as i64,
                        v[0].as_f64().unwrap(),
                        v[1].as_f64().unwrap(),
                        v[2].as_f64().unwrap(),
                        v[3].as_f64().unwrap(),
                        10.0,
                    )
                })
                .collect();
            let expected: Vec<_> = case["signals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect();
            assert_eq!(signals(id, &bars), expected, "{id}");
            let name = format!("candle_{id}");
            let series = crate::dsl::resolve_series(
                &crate::dsl::Operand::Indicator {
                    name: name.clone(),
                    params: vec![],
                },
                &bars,
            );
            let ready = series.iter().position(|v| v.is_finite()).unwrap() + 1;
            assert_eq!(
                ready,
                case["first_ready"].as_u64().unwrap() as usize,
                "{id}"
            );
            assert_eq!(&series[ready - 1..], &expected[ready - 1..], "{id}");
            let req = crate::c1_preparation::requirements::builder(
                &name,
                "value",
                &Default::default(),
                0,
            )
            .unwrap();
            assert_eq!(req.bars as usize, ready);
            assert!(
                crate::indicator_map::resolve_indicator(&name, "unknown", &Default::default())
                    .is_none()
            );
        }
    }
}
