//! SPLIT-P6-U10C: LEAN 17744/a2537513, Apache-2.0, default settings.
//! Preserve the pinned source's unusual accumulators; do not normalize them.
use super::{
    body, lower_shadow, upper, Candle, Decimal, DecimalBar, Setting, BODY, DEFAULTS, DOJI, NEAR,
};

pub(super) fn warmup(id: &str) -> Option<usize> {
    match id {
        "three_outside" | "up_down_gap_three_methods" => Some(3),
        "tasuki_gap" | "stick_sandwich" => Some(8),
        "three_black_crows" => Some(14), // ThreeBlackCrows.cs:45,89: includes window[3].
        "morning_star"
        | "morning_doji_star"
        | "evening_star"
        | "evening_doji_star"
        | "three_white_soldiers"
        | "three_inside"
        | "abandoned_baby"
        | "three_stars_in_south"
        | "advance_block"
        | "stalled_pattern"
        | "upside_gap_two_crows"
        | "two_crows"
        | "unique_three_river"
        | "tristar"
        | "identical_three_crows" => Some(13),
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
fn hi(c: &DecimalBar) -> Decimal {
    c.open.max(c.close)
}
fn lo(c: &DecimalBar) -> Decimal {
    c.open.min(c.close)
}
fn gap_up(c: &DecimalBar, p: &DecimalBar) -> bool {
    lo(c) > hi(p)
}
fn gap_down(c: &DecimalBar, p: &DecimalBar) -> bool {
    hi(c) < lo(p)
}

pub(super) fn signals(id: &str, input: &[Candle], period: usize) -> Vec<f64> {
    let decimal: Vec<_> = input.iter().map(DecimalBar::from_candle).collect();
    let mut out = vec![0.0; input.len()];
    let equal = DEFAULTS[10];
    let far = DEFAULTS[9];
    let shadow_short = DEFAULTS[6];
    let penetration = Decimal::from_parts(3, 0, 0, false, 1);
    // Only these three classes need persistent totals under the pinned defaults.
    let mut morning_short: Option<Decimal> = None;
    let mut abandoned: Option<[Decimal; 3]> = None;
    let mut sandwich_equal: Option<Decimal> = None;
    for output_index in period - 1..input.len() {
        let Some(bars) = decimal[output_index + 1 - period..=output_index]
            .iter()
            .cloned()
            .collect::<Option<Vec<_>>>()
        else {
            out[output_index] = f64::NAN;
            morning_short = None;
            abandoned = None;
            sandwich_equal = None;
            continue;
        };
        let i = period - 1;
        let (a, p, c) = (&bars[i - 2], &bars[i - 1], &bars[i]);
        let (ab, pb, b) = (body(a), body(p), body(c));
        let (ac, pc, cc) = (color(a), color(p), color(c));
        let avg = |setting: Setting, ago: usize| setting.average(&bars, i - ago);
        if output_index == period - 1 {
            match id {
                // MorningStar.cs:103-106: window[1] while Samples=2..11.
                "morning_star" => morning_short = Some(bars[..10].iter().map(body).sum()),
                // AbandonedBaby.cs:103-113: Period=12, IsReady Samples>Period.
                "abandoned_baby" => {
                    abandoned = Some([
                        bars[..10].iter().map(body).sum(),
                        bars[1..11].iter().map(|v| DOJI.range(v)).sum(),
                        bars[2..12].iter().map(body).sum(),
                    ])
                }
                // StickSandwich.cs:75-77 initializes Equal with BodyLong ranges.
                "stick_sandwich" => sandwich_equal = Some(bars[..5].iter().map(body).sum()),
                _ => {}
            }
        }
        let (found, sign) = match id {
            // MorningStar.cs:113-143; other star files:120-150 (EveningStar:113-143).
            "morning_star" | "evening_star" | "morning_doji_star" | "evening_doji_star" => {
                let morning = id.starts_with("morning");
                let third_short = if id == "morning_star" {
                    let Some(total) = morning_short else {
                        out[output_index] = f64::NAN;
                        continue;
                    };
                    morning_short = Some(total + b - body(&bars[i - 10]));
                    total / Decimal::TEN
                } else {
                    avg(BODY, 0)
                };
                (
                    ab > avg(BODY, 2)
                        && pb <= avg(if id.contains("doji") { DOJI } else { BODY }, 1)
                        && b > third_short
                        && if morning {
                            ac < 0.0
                                && gap_down(p, a)
                                && cc > 0.0
                                && c.close > a.close + ab * penetration
                        } else {
                            ac > 0.0
                                && gap_up(p, a)
                                && cc < 0.0
                                && c.close < a.close - ab * penetration
                        },
                    if morning { 1.0 } else { -1.0 },
                )
            }
            // ThreeWhiteSoldiers.cs:118-146.
            "three_white_soldiers" => (
                ac > 0.0
                    && pc > 0.0
                    && cc > 0.0
                    && upper(a) < avg(DOJI, 2)
                    && upper(p) < avg(DOJI, 1)
                    && upper(c) < avg(DOJI, 0)
                    && c.close > p.close
                    && p.close > a.close
                    && p.open > a.open
                    && p.open <= a.close + avg(NEAR, 2)
                    && c.open > p.open
                    && c.open <= p.close + avg(NEAR, 1)
                    && pb > ab - avg(far, 2)
                    && b > pb - avg(far, 1)
                    && b > avg(BODY, 0),
                1.0,
            ),
            // ThreeBlackCrows.cs:87-113, prior white candle is required.
            "three_black_crows" => (
                color(&bars[i - 3]) > 0.0
                    && ac < 0.0
                    && pc < 0.0
                    && cc < 0.0
                    && lower_shadow(a) < avg(DOJI, 2)
                    && lower_shadow(p) < avg(DOJI, 1)
                    && lower_shadow(c) < avg(DOJI, 0)
                    && p.open < a.open
                    && p.open > a.close
                    && c.open < p.open
                    && c.open > p.close
                    && bars[i - 3].high > a.close
                    && a.close > p.close
                    && p.close > c.close,
                -1.0,
            ),
            // ThreeInside.cs:93-107.
            "three_inside" => (
                ab > avg(BODY, 2)
                    && pb <= avg(BODY, 1)
                    && hi(p) < hi(a)
                    && lo(p) > lo(a)
                    && ((ac > 0.0 && cc < 0.0 && c.close < a.open)
                        || (ac < 0.0 && cc > 0.0 && c.close > a.open)),
                -ac,
            ),
            // ThreeOutside.cs:74-91: third candle color is not tested.
            "three_outside" => (
                (pc > 0.0 && ac < 0.0 && p.close > a.open && p.open < a.close && c.close > p.close)
                    || (pc < 0.0
                        && ac > 0.0
                        && p.open > a.close
                        && p.close < a.open
                        && c.close < p.close),
                pc,
            ),
            "abandoned_baby" => {
                let Some([long, doji, short]) = abandoned else {
                    out[output_index] = f64::NAN;
                    continue;
                };
                // AbandonedBaby.cs:120-168: unusual subtraction indices 9,10,11.
                let found = ab > long / Decimal::TEN
                    && pb <= DOJI.factor * (doji / Decimal::TEN)
                    && b > short / Decimal::TEN
                    && ((ac > 0.0
                        && cc < 0.0
                        && c.close < a.close - ab * penetration
                        && p.low > a.high
                        && c.high < p.low)
                        || (ac < 0.0
                            && cc > 0.0
                            && c.close > a.close + ab * penetration
                            && p.high < a.low
                            && c.low > p.high));
                abandoned = Some([
                    long + ab - body(&bars[i - 9]),
                    doji + DOJI.range(p) - DOJI.range(&bars[i - 10]),
                    short + b - body(&bars[i - 11]),
                ]);
                (found, cc)
            }
            // ThreeStarsInSouth.cs:113-141.
            "three_stars_in_south" => (
                ac < 0.0
                    && pc < 0.0
                    && cc < 0.0
                    && ab > avg(BODY, 2)
                    && lower_shadow(a) > ab
                    && pb < ab
                    && p.open > a.close
                    && p.open <= a.high
                    && p.low < a.close
                    && p.low >= a.low
                    && lower_shadow(p) > avg(DOJI, 1)
                    && b < avg(BODY, 0)
                    && lower_shadow(c) < avg(DOJI, 0)
                    && upper(c) < avg(DOJI, 0)
                    && c.low > p.low
                    && c.high < p.high,
                1.0,
            ),
            // AdvanceBlock.cs:127-176, all four alternatives in the original.
            "advance_block" => (
                ac > 0.0
                    && pc > 0.0
                    && cc > 0.0
                    && c.close > p.close
                    && p.close > a.close
                    && p.open > a.open
                    && p.open <= a.close + avg(NEAR, 2)
                    && c.open > p.open
                    && c.open <= p.close + avg(NEAR, 1)
                    && ab > avg(BODY, 2)
                    && upper(a) < avg(shadow_short, 2)
                    && ((pb < ab - avg(far, 2) && b < pb + avg(NEAR, 1))
                        || b < pb - avg(far, 1)
                        || (b < pb
                            && pb < ab
                            && (upper(c) > avg(shadow_short, 0)
                                || upper(p) > avg(shadow_short, 1)))
                        || (b < pb && upper(c) > b)),
                -1.0,
            ),
            // StalledPattern.cs:116-139.
            "stalled_pattern" => (
                ac > 0.0
                    && pc > 0.0
                    && cc > 0.0
                    && c.close > p.close
                    && p.close > a.close
                    && ab > avg(BODY, 2)
                    && pb > avg(BODY, 1)
                    && upper(p) < avg(DOJI, 1)
                    && p.open > a.open
                    && p.open <= a.close + avg(NEAR, 2)
                    && b < avg(BODY, 0)
                    && c.open >= p.close - b - avg(NEAR, 1),
                -1.0,
            ),
            // TasukiGap.cs:78-80 uses Equal range; both Near/Equal are HighLow.
            // Predicate:87-121; strict body-size tolerance.
            "tasuki_gap" => (
                ((gap_up(p, a)
                    && pc > 0.0
                    && cc < 0.0
                    && c.open < p.close
                    && c.open > p.open
                    && c.close < p.open
                    && c.close > hi(a))
                    || (gap_down(p, a)
                        && pc < 0.0
                        && cc > 0.0
                        && c.open < p.open
                        && c.open > p.close
                        && c.close > p.open
                        && c.close < lo(a)))
                    && (pb - b).abs() < avg(NEAR, 1),
                pc,
            ),
            // UpsideGapTwoCrows.cs:95-113.
            "upside_gap_two_crows" => (
                ac > 0.0
                    && ab > avg(BODY, 2)
                    && pc < 0.0
                    && pb <= avg(BODY, 1)
                    && gap_up(p, a)
                    && cc < 0.0
                    && c.open > p.open
                    && c.close < p.close
                    && c.close > a.close,
                -1.0,
            ),
            "stick_sandwich" => {
                let Some(total) = sandwich_equal else {
                    out[output_index] = f64::NAN;
                    continue;
                };
                let tolerance = equal.factor * (total / Decimal::from(5));
                // StickSandwich.cs:84-105, preserve initial BodyLong sum.
                let found = ac < 0.0
                    && pc > 0.0
                    && cc < 0.0
                    && p.low > a.close
                    && c.close <= a.close + tolerance
                    && c.close >= a.close - tolerance;
                sandwich_equal = Some(total + equal.range(a) - equal.range(&bars[i - 7]));
                (found, 1.0)
            }
            // TwoCrows.cs:84-100.
            "two_crows" => (
                ac > 0.0
                    && ab > avg(BODY, 2)
                    && pc < 0.0
                    && gap_up(p, a)
                    && cc < 0.0
                    && c.open < p.open
                    && c.open > p.close
                    && c.close > a.open
                    && c.close < a.close,
                -1.0,
            ),
            // UniqueThreeRiver.cs:93-111.
            "unique_three_river" => (
                ab > avg(BODY, 2)
                    && ac < 0.0
                    && pc < 0.0
                    && p.close > a.close
                    && p.open <= a.open
                    && p.low < a.low
                    && b < avg(BODY, 0)
                    && cc > 0.0
                    && c.open > p.low,
                1.0,
            ),
            // Tristar.cs:82-104: all three bodies use the FIRST candle's average.
            "tristar" => (
                ab <= avg(DOJI, 2)
                    && pb <= avg(DOJI, 2)
                    && b <= avg(DOJI, 2)
                    && ((gap_up(p, a) && hi(c) < hi(p)) || (gap_down(p, a) && lo(c) > lo(p))),
                if gap_down(p, a) { 1.0 } else { -1.0 },
            ),
            // IdenticalThreeCrows.cs:98-121 (Near initialization has Equal's range).
            "identical_three_crows" => (
                ac < 0.0
                    && pc < 0.0
                    && cc < 0.0
                    && lower_shadow(a) < avg(DOJI, 2)
                    && lower_shadow(p) < avg(DOJI, 1)
                    && lower_shadow(c) < avg(DOJI, 0)
                    && a.close > p.close
                    && p.close > c.close
                    && p.open <= a.close + avg(equal, 2)
                    && p.open >= a.close - avg(equal, 2)
                    && c.open <= p.close + avg(equal, 1)
                    && c.open >= p.close - avg(equal, 1),
                -1.0,
            ),
            // UpDownGapThreeMethods.cs:76-101.
            "up_down_gap_three_methods" => (
                ac == pc
                    && pc == -cc
                    && c.open < hi(p)
                    && c.open > lo(p)
                    && c.close < hi(a)
                    && c.close > lo(a)
                    && ((ac > 0.0 && gap_up(p, a)) || (ac < 0.0 && gap_down(p, a))),
                ac,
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
    fn lean17744_u10c_twenty_pattern_sequences() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../contracts/strategy/fixtures/f07-u10c.json"
        ))
        .unwrap();
        assert_eq!(fixture["cases"].as_array().unwrap().len(), 20);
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
