//! SPLIT-P6-U10D: LEAN 17744/a2537513, Apache-2.0, default settings.
use super::{body, color_decimal, hi, lo, lower_shadow, upper, Candle, Decimal, DecimalBar, BODY, DOJI, NEAR};

pub(super) fn warmup(id: &str) -> Option<usize> {
    match id {
        "three_line_strike" => Some(9),
        "concealing_baby_swallow" => Some(14),
        "breakaway" | "ladder_bottom" => Some(15),
        // MatHold.cs:85 and RiseFallThreeMethods.cs:67 use Samples > Period.
        "mat_hold" | "rising_three_methods" | "falling_three_methods" => Some(16),
        _ => None,
    }
}

pub(super) fn signals(id: &str, input: &[Candle], period: usize) -> Vec<f64> {
    let decimal: Vec<_> = input.iter().map(DecimalBar::from_candle).collect();
    let mut out = vec![0.0; input.len()];
    for output_index in period - 1..input.len() {
        let Some(bars) = decimal[output_index + 1 - period..=output_index]
            .iter()
            .cloned()
            .collect::<Option<Vec<_>>>()
        else {
            out[output_index] = f64::NAN;
            continue;
        };
        let i = period - 1;
        let (b, c, d, e) = (&bars[i - 3], &bars[i - 2], &bars[i - 1], &bars[i]);
        let avg = |setting: super::Setting, ago: usize| setting.average(&bars, i - ago);
        let (found, sign) = match id {
            // ThreeLineStrike.cs:87-122; signal is the first three candles' color.
            "three_line_strike" => (
                color_decimal(b) == color_decimal(c)
                    && color_decimal(c) == color_decimal(d)
                    && color_decimal(e) == -color_decimal(d)
                    && c.open >= lo(b) - avg(NEAR, 3)
                    && c.open <= hi(b) + avg(NEAR, 3)
                    && d.open >= lo(c) - avg(NEAR, 2)
                    && d.open <= hi(c) + avg(NEAR, 2)
                    && ((color_decimal(d) > Decimal::ZERO
                        && d.close > c.close
                        && c.close > b.close
                        && e.open > d.close
                        && e.close < b.open)
                        || (color_decimal(d) < Decimal::ZERO
                            && d.close < c.close
                            && c.close < b.close
                            && e.open < d.close
                            && e.close > b.open)),
                color_decimal(d),
            ),
            // Registry name differs: ConcealedBabySwallow.cs:89-112.
            "concealing_baby_swallow" => (
                [b, c, d, e].iter().all(|v| color_decimal(v) < Decimal::ZERO)
                    && lower_shadow(b) < avg(DOJI, 3)
                    && upper(b) < avg(DOJI, 3)
                    && lower_shadow(c) < avg(DOJI, 2)
                    && upper(c) < avg(DOJI, 2)
                    && hi(d) < lo(c)
                    && upper(d) > avg(DOJI, 1)
                    && d.high > c.close
                    && e.high > d.high
                    && e.low < d.low,
                Decimal::ONE,
            ),
            "breakaway" => {
                let a = &bars[i - 4];
                // Breakaway.cs:86-121; third candle color is unrestricted.
                (
                    body(a) > avg(BODY, 4)
                        && color_decimal(a) == color_decimal(b)
                        && color_decimal(b) == color_decimal(d)
                        && color_decimal(d) == -color_decimal(e)
                        && ((color_decimal(a) < Decimal::ZERO
                            && hi(b) < lo(a)
                            && c.high < b.high
                            && c.low < b.low
                            && d.high < c.high
                            && d.low < c.low
                            && e.close > b.open
                            && e.close < a.close)
                            || (color_decimal(a) > Decimal::ZERO
                                && lo(b) > hi(a)
                                && c.high > b.high
                                && c.low > b.low
                                && d.high > c.high
                                && d.low > c.low
                                && e.close < b.open
                                && e.close > a.close)),
                    color_decimal(e),
                )
            }
            "mat_hold" => {
                let a = &bars[i - 4];
                // MatHold.cs:54,114-140; default penetration 0.5, strict bounds.
                (
                    body(a) > avg(BODY, 4)
                        && body(b) < avg(BODY, 3)
                        && body(c) < avg(BODY, 2)
                        && body(d) < avg(BODY, 1)
                        && color_decimal(a) > Decimal::ZERO
                        && color_decimal(b) < Decimal::ZERO
                        && color_decimal(e) > Decimal::ZERO
                        && lo(b) > hi(a)
                        && lo(c) < a.close
                        && lo(d) < a.close
                        && lo(c) > a.close - body(a) / Decimal::TWO
                        && lo(d) > a.close - body(a) / Decimal::TWO
                        && hi(c) < b.open
                        && hi(d) < hi(c)
                        && e.open > d.close
                        && e.close > b.high.max(c.high).max(d.high),
                    Decimal::ONE,
                )
            }
            "rising_three_methods" | "falling_three_methods" => {
                let a = &bars[i - 4];
                let direction = color_decimal(a);
                // RiseFallThreeMethods.cs:97-121. Both registry IDs instantiate
                // this same bidirectional class; condition.signal selects the sign.
                (
                    body(a) > avg(BODY, 4)
                        && body(b) < avg(BODY, 3)
                        && body(c) < avg(BODY, 2)
                        && body(d) < avg(BODY, 1)
                        && body(e) > avg(BODY, 0)
                        && direction == -color_decimal(b)
                        && color_decimal(b) == color_decimal(c)
                        && color_decimal(c) == color_decimal(d)
                        && color_decimal(d) == -color_decimal(e)
                        && [b, c, d].iter().all(|v| lo(v) < a.high && hi(v) > a.low)
                        && c.close * direction < b.close * direction
                        && d.close * direction < c.close * direction
                        && e.open * direction > d.close * direction
                        && e.close * direction > a.close * direction,
                    direction,
                )
            }
            "ladder_bottom" => {
                let a = &bars[i - 4];
                // LadderBottom.cs:84-103.
                (
                    [a, b, c, d].iter().all(|v| color_decimal(v) < Decimal::ZERO)
                        && a.open > b.open
                        && b.open > c.open
                        && a.close > b.close
                        && b.close > c.close
                        && upper(d) > avg(DOJI, 1)
                        && color_decimal(e) > Decimal::ZERO
                        && e.open > d.open
                        && e.close > d.high,
                    Decimal::ONE,
                )
            }
            _ => unreachable!(),
        };
        out[output_index] = if !found {
            0.0
        } else if sign > Decimal::ZERO {
            1.0
        } else {
            -1.0
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lean17744_u10d_seven_pattern_sequences() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../contracts/strategy/fixtures/f07-u10d.json"
        ))
        .unwrap();
        assert_eq!(fixture["cases"].as_array().unwrap().len(), 7);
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
