//! SPLIT-P6-U10B: literal rules from LEAN 17744 (a2537513), Apache-2.0.
//! GapSideBySideWhite is explicitly in this batch but reads three candles.
use super::{body, lower_shadow, upper, Candle, Decimal, DecimalBar, BODY, DEFAULTS, DOJI, NEAR};

pub(super) fn warmup(id: &str) -> Option<usize> {
    match id {
        "engulfing" => Some(3),
        "matching_low" | "matching_high" | "tweezer_top" | "tweezer_bottom" => Some(7),
        "gap_side_by_side_white" => Some(8),
        "harami" | "harami_cross" | "piercing" | "dark_cloud_cover" | "counterattack"
        | "on_neck" | "in_neck" | "thrusting" | "separating_lines" | "kicking"
        | "kicking_by_length" | "homing_pigeon" | "dojistar" => Some(12),
        _ => None,
    }
}

fn color(c: &DecimalBar) -> f64 {
    if c.close >= c.open {
        1.0
    } else {
        -1.0
    }
}
fn body_gap_up(c: &DecimalBar, p: &DecimalBar) -> bool {
    c.open.min(c.close) > p.open.max(p.close)
}
fn body_gap_down(c: &DecimalBar, p: &DecimalBar) -> bool {
    c.open.max(c.close) < p.open.min(p.close)
}

pub(super) fn signals(id: &str, input: &[Candle], period: usize) -> Vec<f64> {
    let decimal: Vec<_> = input.iter().map(DecimalBar::from_candle).collect();
    let mut out = vec![0.0; input.len()];
    let equal = DEFAULTS[10];
    // Counterattack.cs:78-80,111-112 uses input (NOT window[1]) on addition.
    // Preserve the pinned source's cumulative total, not a corrected rolling mean.
    let mut counter_equal_total: Option<Decimal> = None;
    for output_index in period - 1..input.len() {
        let Some(bars) = decimal[output_index + 1 - period..=output_index]
            .iter()
            .cloned()
            .collect::<Option<Vec<_>>>()
        else {
            out[output_index] = f64::NAN;
            counter_equal_total = None;
            continue;
        };
        let i = period - 1;
        let c = &bars[i];
        let p = &bars[i - 1];
        let b = body(c);
        let pb = body(p);
        let cc = color(c);
        let pc = color(p);
        let avg = |setting: super::Setting| setting.average(&bars, i);
        let prev_avg = |setting: super::Setting| setting.average(&bars, i - 1);
        let (found, sign) = match id {
            // Engulfing.cs:73-86: both ends strictly outside; no partial signals.
            "engulfing" => (
                (cc > 0.0 && pc < 0.0 && c.close > p.open && c.open < p.close)
                    || (cc < 0.0 && pc > 0.0 && c.open > p.close && c.close < p.open),
                cc,
            ),
            // Harami.cs / HaramiCross.cs:92-103.
            "harami" | "harami_cross" => (
                pb > prev_avg(BODY)
                    && b <= avg(if id == "harami" { BODY } else { DOJI })
                    && c.close.max(c.open) < p.close.max(p.open)
                    && c.close.min(c.open) > p.close.min(p.open),
                -pc,
            ),
            // Piercing.cs:85-103.
            "piercing" => (
                pc < 0.0
                    && pb > prev_avg(BODY)
                    && cc > 0.0
                    && b > avg(BODY)
                    && c.open < p.low
                    && c.close < p.open
                    && c.close > p.close + pb / Decimal::TWO,
                1.0,
            ),
            // DarkCloudCover.cs:48,100-115: default penetration = 0.5.
            "dark_cloud_cover" => (
                pc > 0.0
                    && pb > prev_avg(BODY)
                    && cc < 0.0
                    && c.open > p.high
                    && c.close > p.open
                    && c.close < p.close - pb / Decimal::TWO,
                -1.0,
            ),
            "counterattack" => {
                if output_index == period - 1 {
                    counter_equal_total =
                        Some(bars[i - 6..i - 1].iter().map(|bar| equal.range(bar)).sum());
                }
                let Some(total) = counter_equal_total else {
                    out[output_index] = f64::NAN;
                    continue;
                };
                let tolerance = equal.factor * (total / Decimal::from(equal.period));
                let found = pc == -cc
                    && pb > prev_avg(BODY)
                    && b > avg(BODY)
                    && c.close <= p.close + tolerance
                    && c.close >= p.close - tolerance;
                counter_equal_total = Some(total + equal.range(c) - equal.range(&bars[i - 6]));
                (found, cc)
            }
            // OnNeck.cs:92-107; InNeck.cs:92-107; Thrusting.cs:94-110.
            "on_neck" | "in_neck" | "thrusting" => {
                let tolerance = prev_avg(equal);
                let close = match id {
                    "on_neck" => c.close <= p.low + tolerance && c.close >= p.low - tolerance,
                    "in_neck" => c.close <= p.close + tolerance && c.close >= p.close,
                    _ => c.close > p.close + tolerance && c.close <= p.close + pb / Decimal::TWO,
                };
                (
                    pc < 0.0 && pb > prev_avg(BODY) && cc > 0.0 && c.open < p.low && close,
                    -1.0,
                )
            }
            // SeparatingLines.cs:101-123.
            "separating_lines" => (
                pc == -cc
                    && c.open <= p.open + prev_avg(equal)
                    && c.open >= p.open - prev_avg(equal)
                    && b > avg(BODY)
                    && if cc > 0.0 {
                        lower_shadow(c) < avg(DOJI)
                    } else {
                        upper(c) < avg(DOJI)
                    },
                cc,
            ),
            // Kicking.cs:94-114; KickingByLength.cs:95-115 (ties choose previous).
            "kicking" | "kicking_by_length" => (
                pc == -cc
                    && pb > prev_avg(BODY)
                    && upper(p) < prev_avg(DOJI)
                    && lower_shadow(p) < prev_avg(DOJI)
                    && b > avg(BODY)
                    && upper(c) < avg(DOJI)
                    && lower_shadow(c) < avg(DOJI)
                    && ((pc < 0.0 && c.low > p.high) || (pc > 0.0 && c.high < p.low)),
                if id == "kicking_by_length" && b <= pb {
                    pc
                } else {
                    cc
                },
            ),
            // MatchingLow.cs:81-92.
            "matching_low" => (
                pc < 0.0
                    && cc < 0.0
                    && c.close <= p.close + prev_avg(equal)
                    && c.close >= p.close - prev_avg(equal),
                1.0,
            ),
            // U38 project rules: MatchingLow Equal window, inclusive endpoints.
            "matching_high" | "tweezer_top" | "tweezer_bottom" => {
                let (colors, current, previous, sign) = match id {
                    "matching_high" => (pc > 0.0 && cc > 0.0, c.close, p.close, -1.0),
                    "tweezer_top" => (pc > 0.0 && cc < 0.0, c.high, p.high, -1.0),
                    _ => (pc < 0.0 && cc > 0.0, c.low, p.low, 1.0),
                };
                (colors && (current - previous).abs() <= prev_avg(equal), sign)
            }
            // GapSideBySideWhite.cs:95-114: window[2] is required by this class.
            "gap_side_by_side_white" => {
                let first = &bars[i - 2];
                let up = body_gap_up(p, first);
                (
                    ((up && body_gap_up(c, first))
                        || (body_gap_down(p, first) && body_gap_down(c, first)))
                        && pc > 0.0
                        && cc > 0.0
                        && b >= pb - prev_avg(NEAR)
                        && b <= pb + prev_avg(NEAR)
                        && c.open >= p.open - prev_avg(equal)
                        && c.open <= p.open + prev_avg(equal),
                    if up { 1.0 } else { -1.0 },
                )
            }
            // HomingPigeon.cs:92-107.
            "homing_pigeon" => (
                pc < 0.0
                    && cc < 0.0
                    && pb > prev_avg(BODY)
                    && b <= avg(BODY)
                    && c.open < p.open
                    && c.close > p.close,
                1.0,
            ),
            // DojiStar.cs:94-107.
            "dojistar" => (
                pb > prev_avg(BODY)
                    && b <= avg(DOJI)
                    && ((pc > 0.0 && body_gap_up(c, p)) || (pc < 0.0 && body_gap_down(c, p))),
                -pc,
            ),
            _ => unreachable!(),
        };
        out[output_index] = if found { sign } else { 0.0 };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lean17744_u10b_sixteen_pattern_sequences() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../contracts/strategy/fixtures/f07-u10b.json"
        ))
        .unwrap();
        assert_eq!(fixture["cases"].as_array().unwrap().len(), 16);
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
            assert_eq!(crate::candlestick::signals(id, &bars), expected, "{id}");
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
