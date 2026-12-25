use super::*;
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn approx(a: f64, b: f64, eps: f64) -> bool {
        if a.is_nan() || b.is_nan() {
            return false;
        }
        (a - b).abs() < eps
    }

    fn ts(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        let naive = NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|date| date.and_hms_opt(hour, minute, 0))
            .expect("valid KST wall clock");
        crate::candle_time::kst_naive_to_epoch(naive)
    }

    #[test]
    fn vwap_uses_typical_price_volume_and_guards_warmup_and_zero_volume() {
        let candles = vec![
            Candle::new(1, 1.0, 3.0, 1.0, 2.0, 1.0),
            Candle::new(2, 3.0, 5.0, 3.0, 4.0, 2.0),
            Candle::new(3, 5.0, 7.0, 5.0, 6.0, 1.0),
        ];
        let values = vwap(&candles, 2);
        assert!(values[0].is_nan());
        assert!(approx(values[1], 10.0 / 3.0, 1e-9));
        assert!(approx(values[2], 14.0 / 3.0, 1e-9));
        assert!(vwap(&candles, 0).iter().all(|value| value.is_nan()));
        assert!(vwap(&candles, 4).iter().all(|value| value.is_nan()));

        let zero_volume = candles
            .iter()
            .cloned()
            .map(|mut candle| {
                candle.volume = 0.0;
                candle
            })
            .collect::<Vec<_>>();
        assert!(vwap(&zero_volume, 2).iter().all(|value| value.is_nan()));
    }

    #[test]
    fn close_only_g4_indicators_are_aligned_and_numerically_defined() {
        let values = [1.0, 2.0, 3.0, 4.0];
        let variances = variance(&values, 2);
        let deviations = stddev(&values, 2);
        assert!(variances[0].is_nan());
        assert!(approx(variances[1], 0.25, 1e-12));
        assert!(approx(deviations[1], 0.5, 1e-12));

        let disparity_values = disparity(&values, 2);
        assert!(approx(disparity_values[1], 2.0 / 1.5 * 100.0, 1e-12));

        let apo_values = apo(&values, 2, 3);
        assert!(apo_values[1].is_nan());
        assert!(approx(apo_values[2], 0.5, 1e-12));

        let midpoint_values = midpoint(&values, 3);
        assert!(midpoint_values[1].is_nan());
        assert!(approx(midpoint_values[2], 2.0, 1e-12));

        for series in [
            variance(&values, 0),
            stddev(&values, 0),
            disparity(&values, 0),
            apo(&values, 0, 3),
            midpoint(&values, 0),
        ] {
            assert!(series.iter().all(|value| value.is_nan()));
        }
    }

    #[test]
    fn ohlc_g4_indicators_obey_formulas_and_warmup() {
        let high = [2.0, 3.0, 4.0];
        let low = [0.0, 1.0, 2.0];
        let close = [1.0, 2.0, 3.0];

        assert!(approx(cci(&high, &low, &close, 3)[2], 100.0, 1e-9));
        assert!(approx(williams_r(&high, &low, &close, 3)[2], -25.0, 1e-9));
        assert!(approx(midprice(&high, &low, 3)[2], 2.0, 1e-9));

        let aroon_up = aroon_line(&[1.0, 3.0, 2.0], 2, true);
        let aroon_down = aroon_line(&[3.0, 2.0, 1.0], 2, false);
        assert!(approx(aroon_up[2], 50.0, 1e-9));
        assert!(approx(aroon_down[2], 100.0, 1e-9));
        assert!(approx(
            aroon(&[1.0, 3.0, 2.0], &[3.0, 2.0, 1.0], 2, 2)[2],
            -50.0,
            1e-9
        ));

        let donchian_values = donchian(&high, &low, 2);
        assert!(approx(donchian_values.upper[2], 4.0, 1e-9));
        assert!(approx(donchian_values.middle[2], 2.5, 1e-9));
        assert!(approx(donchian_values.lower[2], 1.0, 1e-9));

        let keltner_values = keltner(&high, &low, &close, 2, 2.0);
        assert!(keltner_values.upper[0].is_nan());
        assert!(keltner_values.upper[2].is_finite());
        let acceleration_values = accbands(&high, &low, &close, 2, 4.0);
        assert!(acceleration_values.upper[0].is_nan());
        assert!(acceleration_values.upper[2].is_finite());

        let vortex_values = vortex(&high, &low, &close, 2);
        assert!(vortex_values.plus[1].is_nan());
        assert!(vortex_values.plus[2].is_finite());
        assert!(vortex_values.minus[2].is_finite());
    }

    #[test]
    fn pivot_publishes_only_on_confirmation_bar_and_forward_fills() {
        let highs = [1.0, 2.0, 5.0, 4.0, 3.0, 6.0, 5.0, 4.0];
        let values = pivot(&highs, 2, 2, true);
        assert!(values[..4].iter().all(|value| value.is_nan()));
        assert_eq!(values[4], 5.0);
        assert_eq!(values[5], 5.0);
        assert_eq!(values[6], 5.0);
        assert_eq!(values[7], 6.0);

        let prefix = pivot(&highs[..5], 2, 2, true);
        assert!(prefix
            .iter()
            .zip(&values[..5])
            .all(|(left, right)| (left.is_nan() && right.is_nan()) || left == right));
    }

    #[test]
    fn volume_g4_indicators_use_aligned_volume_and_guard_zero_denominators() {
        let close = [1.0, 2.0, 2.0, 1.0];
        let volume = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(obv(&close, &volume), vec![0.0, 20.0, 20.0, -20.0]);

        let weighted = vwma(&close, &volume, 2);
        assert!(weighted[0].is_nan());
        assert!(approx(weighted[1], 5.0 / 3.0, 1e-9));
        assert!(vwma(&close, &[0.0; 4], 2)
            .iter()
            .all(|value| value.is_nan()));

        let movement = eom(&[2.0, 3.0, 4.0], &[0.0, 1.0, 2.0], &[100.0; 3], 2, 100.0);
        assert!(movement[1].is_nan());
        assert!(approx(movement[2], 2.0, 1e-9));
    }

    #[test]
    fn definition_sensitive_g4_indicators_follow_causal_runtime_semantics() {
        let open = [0.0; 6];
        let high = [2.0; 6];
        let low = [0.0; 6];
        let close = [1.0; 6];
        let vigor = rvi(&open, &high, &low, &close, 2);
        assert!(vigor[3].is_nan());
        assert!(approx(vigor[4], 0.5, 1e-9));

        let ichimoku_values = ichimoku(
            &[2.0, 3.0, 4.0],
            &[0.0, 1.0, 2.0],
            &[1.0, 2.0, 3.0],
            2,
            3,
            3,
        );
        // 전환선·기준선은 이동하지 않는다.
        assert!(approx(ichimoku_values.tenkan[2], 2.5, 1e-9));
        assert!(approx(ichimoku_values.kijun[2], 2.0, 1e-9));
        // 선행스팬·후행스팬은 기준선 기간(=3)만큼 뒤로 민 값이다. 봉이 3개뿐이라
        // 아직 비교 기준이 없어 전부 NaN 이어야 한다. 이동 자체의 정확성은
        // `ichimoku_chikou_is_the_lagged_reference_not_todays_close` 와
        // `ichimoku_leading_spans_are_shifted_to_what_is_drawn_at_the_bar` 가 고정한다.
        assert!(ichimoku_values.senkou_a.iter().all(|v| v.is_nan()));
        assert!(ichimoku_values.senkou_b.iter().all(|v| v.is_nan()));
        assert!(ichimoku_values.chikou.iter().all(|v| v.is_nan()));

        let spike = augen(&[1.0, 2.0, 2.0, 4.0], 2);
        assert!(spike[1].is_nan());
        assert!(approx(spike[3], 2.0, 1e-9));

        let volatility = volatility_ind(&[100.0, 110.0, 99.0], 2);
        assert!(volatility[1].is_nan());
        assert!(approx(volatility[2], 10.0, 1e-9));

        let up = consecutive(&[1.0, 2.0, 3.0, 3.0, 2.0], true);
        let down = consecutive(&[3.0, 2.0, 1.0, 1.0, 2.0], false);
        assert!(up[0].is_nan() && down[0].is_nan());
        assert_eq!(&up[1..], &[1.0, 2.0, 0.0, 0.0]);
        assert_eq!(&down[1..], &[1.0, 2.0, 0.0, 0.0]);
    }

    #[test]
    fn sma_basic() {
        let s = sma(&[1.0, 2.0, 3.0, 4.0, 5.0], 3);
        assert!(s[0].is_nan() && s[1].is_nan());
        assert_eq!(&s[2..], &[2.0, 3.0, 4.0]);
    }

    #[test]
    fn ema_converges_to_constant() {
        let v = vec![5.0; 50];
        let e = ema(&v, 10);
        assert!(approx(e[49], 5.0, 1e-9));
    }

    #[test]
    fn rsi_overbought() {
        // strictly increasing → RSI should be 100
        let v: Vec<f64> = (1..=30).map(|x| x as f64).collect();
        let r = rsi(&v, 14);
        assert!(approx(r[29], 100.0, 1e-9));
    }

    #[test]
    fn rsi_oversold() {
        let v: Vec<f64> = (1..=30).rev().map(|x| x as f64).collect();
        let r = rsi(&v, 14);
        assert!(approx(r[29], 0.0, 1e-9));
    }

    #[test]
    fn macd_returns_aligned_lengths() {
        let v: Vec<f64> = (1..=100).map(|x| x as f64).collect();
        let m = macd(&v, 12, 26, 9);
        assert_eq!(m.macd.len(), 100);
        assert_eq!(m.signal.len(), 100);
        assert_eq!(m.hist.len(), 100);
        // last point must be defined
        assert!(!m.macd[99].is_nan());
        assert!(!m.signal[99].is_nan());
        assert!(!m.hist[99].is_nan());
    }

    #[test]
    fn bbands_centered_on_sma() {
        let v: Vec<f64> = (1..=30).map(|x| x as f64).collect();
        let b = bbands(&v, 20, 2.0);
        let s = sma(&v, 20);
        assert!(approx(b.middle[29], s[29], 1e-9));
        assert!(b.upper[29] > b.middle[29]);
        assert!(b.lower[29] < b.middle[29]);
    }

    #[test]
    fn atr_constant_range() {
        let h = vec![10.0; 30];
        let l = vec![9.0; 30];
        let c = vec![9.5; 30];
        let a = atr(&h, &l, &c, 14);
        assert!(approx(a[29], 1.0, 1e-9));
    }

    #[test]
    fn stoch_extremes() {
        let h: Vec<f64> = (1..=30).map(|x| x as f64).collect();
        let l: Vec<f64> = (1..=30).map(|x| x as f64 - 1.0).collect();
        let c = h.clone();
        let (k, d) = stoch(&h, &l, &c, 14, 3);
        assert!(approx(k[29], 100.0, 1e-9));
        assert!(approx(d[29], 100.0, 1e-9));
    }

    #[test]
    fn rolling_high_low() {
        let v = vec![1.0, 5.0, 3.0, 2.0, 8.0];
        let h = rolling_high(&v, 3);
        let l = rolling_low(&v, 3);
        assert_eq!(&h[2..], &[5.0, 5.0, 8.0]);
        assert_eq!(&l[2..], &[1.0, 2.0, 2.0]);
    }

    /// **회귀 고정: 후행스팬은 죽은 출력이면 안 된다.**
    ///
    /// 종전 구현은 `chikou = 종가` 그대로라 `close > chikou` 가 `종가 > 종가`,
    /// 즉 항상 거짓이었다. 후행스팬 신호의 실제 의미는 "오늘 종가가 26봉 전
    /// 가격 위에 있나" 이므로, 비교 기준인 **26봉 전 종가**를 돌려줘야 한다.
    #[test]
    fn ichimoku_chikou_is_the_lagged_reference_not_todays_close() {
        let n = 40usize;
        let close: Vec<f64> = (0..n).map(|i| 100.0 + i as f64).collect();
        let high: Vec<f64> = close.iter().map(|c| c + 1.0).collect();
        let low: Vec<f64> = close.iter().map(|c| c - 1.0).collect();
        let displacement = 26usize;
        let out = ichimoku(&high, &low, &close, 9, displacement, 52);

        // 앞쪽 26봉은 비교 기준이 없다.
        assert!(out.chikou[..displacement].iter().all(|v| v.is_nan()));
        // 이후는 26봉 전 종가.
        for i in displacement..n {
            assert_eq!(out.chikou[i], close[i - displacement], "index {i}");
        }
        // 상승 계열이므로 "오늘 종가 > 26봉 전 종가" 가 참이어야 한다 —
        // 죽은 출력(종가 그대로)이면 이 단언이 깨진다.
        assert!(close[n - 1] > out.chikou[n - 1]);
    }

    /// 선행스팬은 봉 `i` 자리에 **그려진** 구름값(26봉 전 계산분)이어야 한다.
    /// 안 밀면 26봉 뒤에나 그려질 구름과 가격을 비교하게 되어 "구름 위"가 아니다.
    #[test]
    fn ichimoku_leading_spans_are_shifted_to_what_is_drawn_at_the_bar() {
        let n = 120usize;
        let close: Vec<f64> = (0..n)
            .map(|i| 100.0 + (i as f64 * 0.7).sin() * 10.0)
            .collect();
        let high: Vec<f64> = close.iter().map(|c| c + 1.0).collect();
        let low: Vec<f64> = close.iter().map(|c| c - 1.0).collect();
        let (tenkan_p, kijun_p, senkou_b_p) = (9usize, 26usize, 52usize);
        let out = ichimoku(&high, &low, &close, tenkan_p, kijun_p, senkou_b_p);

        let tenkan = midprice(&high, &low, tenkan_p);
        let kijun = midprice(&high, &low, kijun_p);
        let raw_b = midprice(&high, &low, senkou_b_p);
        for i in kijun_p..n {
            let source = i - kijun_p;
            if tenkan[source].is_nan() || kijun[source].is_nan() {
                assert!(out.senkou_a[i].is_nan(), "index {i}");
            } else {
                assert_eq!(
                    out.senkou_a[i],
                    (tenkan[source] + kijun[source]) / 2.0,
                    "index {i}"
                );
            }
            assert_eq!(
                out.senkou_b[i].is_nan(),
                raw_b[source].is_nan(),
                "index {i}"
            );
            if !raw_b[source].is_nan() {
                assert_eq!(out.senkou_b[i], raw_b[source], "index {i}");
            }
        }
        // 전환선·기준선은 이동하지 않는다(차트에서도 제자리).
        // NaN != NaN 이라 Vec 통째 비교는 못 쓴다 — 비트패턴으로 대조한다.
        let same = |left: &[f64], right: &[f64]| {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        };
        assert!(same(&out.tenkan, &tenkan));
        assert!(same(&out.kijun, &kijun));
    }

    #[test]
    fn shifted_extrema_excludes_latest_bars() {
        let highs = vec![10.0, 11.0, 15.0, 12.0, 13.0];
        let lows = vec![7.0, 8.0, 9.0, 6.0, 10.0];
        let high_ref = shifted_rolling_high(&highs, 3, 1);
        let low_ref = shifted_rolling_low(&lows, 3, 1);
        assert!(high_ref[2].is_nan());
        assert_eq!(high_ref[3], 15.0);
        assert_eq!(high_ref[4], 15.0);
        assert_eq!(low_ref[3], 7.0);
        assert_eq!(low_ref[4], 6.0);
    }

    #[test]
    fn pullback_and_rebound_levels_follow_reference_extrema() {
        let highs = vec![10.0, 11.0, 15.0, 12.0, 13.0];
        let lows = vec![7.0, 8.0, 9.0, 6.0, 10.0];
        let high_trigger = high_pullback_level(&highs, 3, 1, 10.0);
        let low_trigger = low_rebound_level(&lows, 3, 1, 50.0);
        assert_eq!(high_trigger[4], 13.5);
        assert_eq!(low_trigger[4], 9.0);
        // Breakout level lifts the same rolling-high reference (15) by +10% -> 16.5.
        let breakout_trigger = high_breakout_level(&highs, 3, 1, 10.0);
        assert_eq!(breakout_trigger[4], 16.5);
    }

    #[test]
    fn roc_reports_percent_change() {
        let r = roc(&[100.0, 110.0, 121.0], 1);
        assert!(r[0].is_nan());
        assert!(approx(r[1], 10.0, 1e-9));
        assert!(approx(r[2], 10.0, 1e-9));
    }

    #[test]
    fn momentum_reports_percent_change() {
        // P1-01: UI/LEAN MomentumPercent parity — 10 -> 15 over 2 bars is +50%, not +5.
        let m = momentum(&[10.0, 11.0, 15.0], 2);
        assert!(m[0].is_nan());
        assert!(m[1].is_nan());
        assert!(approx(m[2], 50.0, 1e-9));
    }

    #[test]
    fn momentum_keeps_zero_or_non_finite_base_unknown() {
        let zero_base = momentum(&[0.0, 5.0, 10.0], 1);
        assert!(zero_base[1].is_nan(), "zero base must stay NaN");
        assert!(approx(zero_base[2], 100.0, 1e-9));
        let non_finite = momentum(&[f64::NAN, 10.0, 20.0, f64::INFINITY], 1);
        assert!(non_finite[1].is_nan(), "NaN base must stay NaN");
        assert!(approx(non_finite[2], 100.0, 1e-9));
        assert!(non_finite[3].is_nan(), "INF current must stay NaN");
        let inf_base = momentum(&[f64::INFINITY, 10.0], 1);
        assert!(inf_base[1].is_nan(), "INF base must stay NaN");
    }

    #[test]
    fn ibs_scales_close_inside_range() {
        let i = ibs(&[10.0, 11.0], &[6.0, 7.0], &[8.0, 11.0]);
        assert!(approx(i[0], 0.5, 1e-9));
        assert!(approx(i[1], 1.0, 1e-9));
    }

    #[test]
    fn volume_ratio_compares_current_bar_to_shifted_average() {
        let ratio = volume_ratio(&[10.0, 10.0, 10.0, 30.0, 15.0], 3, 1);
        assert!(ratio[0].is_nan());
        assert!(ratio[1].is_nan());
        assert!(ratio[2].is_nan());
        assert!(approx(ratio[3], 3.0, 1e-9));
        assert!(approx(ratio[4], 0.9, 1e-9));
    }

    fn et_ts(day: u32, hour: u32, minute: u32) -> i64 {
        use chrono::TimeZone;
        chrono_tz::America::New_York
            .with_ymd_and_hms(2024, 7, day, hour, minute, 0)
            .unwrap()
            .timestamp()
    }

    /// 5-minute US bars from `from` (day, h, m) for `count` bars; the high encodes
    /// the bar index (`base + i`) and the low is `high - 1`.
    fn us_bars(from: (u32, u32, u32), count: usize, base: f64) -> Vec<Candle> {
        (0..count)
            .map(|i| {
                let ts = et_ts(from.0, from.1, from.2) + 300 * i as i64;
                let high = base + i as f64;
                Candle::new(ts, high - 0.5, high, high - 1.0, high - 0.5, 10.0)
            })
            .collect()
    }

    const NY: Option<&str> = Some("America/New_York");

    #[test]
    fn us_opening_range_regular_ignores_premarket_and_kst_midnight() {
        // 04:00..09:25 premarket (high 500+), then 09:30.. regular (high 100+).
        let mut candles = us_bars((1, 4, 0), 66, 500.0);
        candles.extend(us_bars((1, 9, 30), 12, 100.0));
        candles.extend(us_bars((2, 4, 0), 3, 700.0));
        let (high, low, mid, pct) =
            opening_range_components_for_session(&candles, 3, NY, Some("regular"));
        assert!(high[..68].iter().all(|v| v.is_nan()), "premarket + first two regular bars");
        // Frozen on the third regular bar: highs 100,101,102 / lows 99,100,101.
        assert!(approx(high[68], 102.0, 1e-9) && approx(low[68], 99.0, 1e-9));
        assert!(approx(mid[68], 100.5, 1e-9));
        assert!(approx(pct[68], 3.0 / 99.0 * 100.0, 1e-9));
        // 10:00 ET (= 23:00 KST) and 11:00 ET (= 00:00 KST next day) do not reset.
        for index in 66 + 6..66 + 12 {
            assert!(approx(high[index], 102.0, 1e-9), "bar {index}");
        }
        // Next day's premarket bars stay outside the regular window.
        assert!(high[78..].iter().all(|v| v.is_nan()));
    }

    #[test]
    fn us_opening_range_premarket_and_after_use_their_own_window_start() {
        let mut candles = us_bars((1, 4, 0), 4, 50.0);
        candles.extend(us_bars((1, 9, 30), 4, 100.0));
        candles.extend(us_bars((1, 16, 0), 4, 200.0));
        let pre = opening_range_components_for_session(&candles, 2, NY, Some("premarket"));
        assert!(pre.0[0].is_nan() && approx(pre.0[1], 51.0, 1e-9) && approx(pre.1[1], 49.0, 1e-9));
        assert!(approx(pre.0[3], 51.0, 1e-9));
        assert!(pre.0[4..].iter().all(|v| v.is_nan()));
        let after = opening_range_components_for_session(&candles, 2, NY, Some("after"));
        assert!(after.0[..9].iter().all(|v| v.is_nan()));
        assert!(approx(after.0[9], 201.0, 1e-9) && approx(after.1[9], 199.0, 1e-9));
    }

    #[test]
    fn us_opening_range_daytime_starts_at_2000_and_crosses_midnight() {
        // 2024-07-01 19:55 after-hours bar, then 20:00 start through 00:10 next day.
        let mut candles = us_bars((1, 19, 55), 1, 900.0);
        candles.extend(us_bars((1, 23, 55), 1, 10.0));
        candles.extend(us_bars((2, 0, 0), 3, 11.0));
        let day = opening_range_components_for_session(&candles, 3, NY, Some("daytime"));
        assert!(day.0[..3].iter().all(|v| v.is_nan()));
        // 23:55 / 00:00 / 00:05 are one trading date: highs 10, 11, 12.
        assert!(approx(day.0[3], 12.0, 1e-9) && approx(day.1[3], 9.0, 1e-9));
        // A 20:00 start on the next ET date opens a new trading date.
        let mut candles = us_bars((1, 20, 0), 3, 30.0);
        candles.extend(us_bars((2, 20, 0), 3, 60.0));
        let day = opening_range_components_for_session(&candles, 3, NY, Some("daytime"));
        assert!(approx(day.0[2], 32.0, 1e-9) && approx(day.0[5], 62.0, 1e-9));
        // No daytime bars in the input => nothing is produced.
        let regular = us_bars((1, 9, 30), 6, 100.0);
        let none = opening_range_components_for_session(&regular, 3, NY, Some("daytime"));
        assert!(none.0.iter().all(|v| v.is_nan()));
    }

    #[test]
    fn opening_range_for_session_delegates_when_not_a_us_session() {
        let candles = vec![
            Candle::new(ts(2026, 1, 2, 9, 0), 10.0, 11.0, 9.0, 10.5, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 1), 10.5, 12.0, 8.0, 11.0, 120.0),
            Candle::new(ts(2026, 1, 3, 9, 0), 20.0, 21.0, 19.0, 20.5, 100.0),
            Candle::new(ts(2026, 1, 3, 9, 1), 20.5, 22.0, 18.0, 21.0, 120.0),
        ];
        let base = opening_range_components(&candles, 2);
        for (zone, session) in [
            (Some("Asia/Seoul"), Some("J")),
            (Some("Asia/Seoul"), Some("regular")),
            (None, None),
            (NY, None),
            (NY, Some("unknown")),
        ] {
            let got = opening_range_components_for_session(&candles, 2, zone, session);
            for (a, b) in [(&got.0, &base.0), (&got.1, &base.1), (&got.2, &base.2), (&got.3, &base.3)] {
                assert_eq!(
                    a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                    b.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
                );
            }
        }
    }

    #[test]
    fn opening_range_freezes_per_session_and_resets_next_day() {
        let candles = vec![
            Candle::new(ts(2026, 1, 2, 9, 0), 10.0, 11.0, 9.0, 10.5, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 1), 10.5, 12.0, 8.0, 11.0, 120.0),
            Candle::new(ts(2026, 1, 2, 9, 2), 11.0, 13.0, 10.0, 12.5, 140.0),
            Candle::new(ts(2026, 1, 3, 9, 0), 20.0, 21.0, 19.0, 20.5, 100.0),
            Candle::new(ts(2026, 1, 3, 9, 1), 20.5, 22.0, 18.0, 21.0, 120.0),
        ];

        let high = opening_range_high(&candles, 2);
        let low = opening_range_low(&candles, 2);
        let mid = opening_range_mid(&candles, 2);
        let range_pct = opening_range_range_pct(&candles, 2);

        assert!(high[0].is_nan() && low[0].is_nan());
        assert!(approx(high[1], 12.0, 1e-9));
        assert!(approx(low[1], 8.0, 1e-9));
        assert!(approx(mid[2], 10.0, 1e-9));
        assert!(approx(range_pct[2], 50.0, 1e-9));
        assert!(high[3].is_nan() && low[3].is_nan());
        assert!(approx(high[4], 22.0, 1e-9));
        assert!(approx(low[4], 18.0, 1e-9));
    }

    #[test]
    fn time_window_guard_interprets_utc_epoch_as_kst_wall_clock() {
        let candles = vec![
            Candle::new(ts(2026, 1, 2, 9, 0), 10.0, 11.0, 9.0, 10.5, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 30), 10.5, 11.5, 10.0, 11.0, 120.0),
            Candle::new(ts(2026, 1, 2, 15, 5), 11.0, 11.2, 10.8, 10.9, 80.0),
        ];

        let allow_entry = time_window_guard_allow_entry(&candles, 930, 1450, 1500, false);
        let force_exit = time_window_guard_force_exit(&candles, 930, 1450, 1500, false);
        let overnight = time_window_guard_overnight_allowed(&candles, 930, 1450, 1500, false);

        assert!(approx(allow_entry[0], 0.0, 1e-9));
        assert!(approx(allow_entry[1], 1.0, 1e-9));
        assert!(approx(allow_entry[2], 0.0, 1e-9));
        assert!(approx(force_exit[0], 0.0, 1e-9));
        assert!(approx(force_exit[1], 0.0, 1e-9));
        assert!(approx(force_exit[2], 1.0, 1e-9));
        assert!(approx(overnight[0], 0.0, 1e-9));
        assert!(approx(overnight[1], 0.0, 1e-9));
        assert!(approx(overnight[2], 0.0, 1e-9));
    }

    fn utc_ts(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, mo, d)
            .and_then(|date| date.and_hms_opt(h, mi, 0))
            .expect("valid UTC wall clock")
            .and_utc()
            .timestamp()
    }

    #[test]
    fn time_window_guard_in_tz_follows_market_zone_and_dst() {
        let bar = |t: i64| Candle::new(t, 10.0, 11.0, 9.0, 10.5, 100.0);
        // (UTC bars: 09:30 ET, 15:50 ET) in EST (winter) and EDT (summer).
        for (m, d, open_h, close_h) in [(1, 15, 14, 20), (7, 15, 13, 19)] {
            let candles = vec![bar(utc_ts(2026, m, d, open_h, 30)), bar(utc_ts(2026, m, d, close_h, 50))];
            let (allow, force, _) = time_window_guard_components_in_tz(
                &candles, 930, 1530, 1550, false, Some("America/New_York"),
            );
            assert_eq!(allow, vec![1.0, 0.0], "allow_entry month {m}");
            assert_eq!(force, vec![0.0, 1.0], "force_exit month {m}");
            // KST reading of the same instants is the opposite/unrelated clock.
            let kst = time_window_guard_allow_entry(&candles, 930, 1530, 1550, false);
            assert_ne!(kst, allow, "KST default must differ for month {m}");
        }
    }

    #[test]
    fn time_window_guard_in_tz_none_or_unknown_keeps_kst() {
        let candles = vec![Candle::new(ts(2026, 1, 2, 9, 30), 10.0, 11.0, 9.0, 10.5, 100.0)];
        let base = time_window_guard_allow_entry(&candles, 930, 1450, 1500, false);
        for tz in [None, Some("Asia/Seoul"), Some("not/a_zone")] {
            let (allow, _, _) = time_window_guard_components_in_tz(&candles, 930, 1450, 1500, false, tz);
            assert_eq!(allow, base);
        }
        assert_eq!(base, vec![1.0]);
    }

    #[test]
    fn rsi_regime_detects_bull_and_bear_contexts() {
        let rising: Vec<f64> = (1..=40).map(|value| value as f64).collect();
        let falling: Vec<f64> = (1..=40).rev().map(|value| value as f64).collect();

        let bull = rsi_regime_bull(&rising, 14, 3, 60.0);
        let bear = rsi_regime_bear(&falling, 14, 3, 40.0);

        assert!(approx(bull[39], 1.0, 1e-9));
        assert!(approx(bear[39], 1.0, 1e-9));
    }

    #[test]
    fn range_compression_reports_recent_box_vs_baseline_box_ratio() {
        let candles = vec![
            Candle::new(ts(2026, 1, 2, 9, 0), 0.0, 15.0, 5.0, 10.0, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 1), 0.0, 14.0, 6.0, 10.0, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 2), 0.0, 13.0, 7.0, 10.0, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 3), 0.0, 12.0, 8.0, 10.0, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 4), 0.0, 11.0, 9.0, 10.0, 100.0),
        ];

        let compression = range_compression(&candles, 2, 2, 1);
        assert!(compression[0].is_nan());
        assert!(compression[1].is_nan());
        assert!(compression[2].is_nan());
        assert!(compression[3].is_nan());
        assert!(approx(compression[4], 0.6, 1e-9));
    }

    #[test]
    fn macd_divergence_detects_bull_and_bear_reversal_shapes() {
        let bullish_prices = vec![
            15.0, 14.0, 13.0, 12.0, 11.0, 10.0, 11.0, 10.5, 10.0, 10.8, 9.5, 10.5, 11.0,
        ];
        let bearish_prices = vec![
            8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 12.0, 12.5, 12.2, 12.8, 13.2, 12.6, 12.0,
        ];

        let bull = macd_divergence_bull(&bullish_prices, 3, 6, 3, 1, 8);
        let bear = macd_divergence_bear(&bearish_prices, 3, 6, 3, 1, 8);

        assert!(approx(bull[12], 1.0, 1e-9));
        assert!(approx(bear[12], 1.0, 1e-9));
    }

    #[test]
    fn stochastic_divergence_detects_bull_and_bear_reversal_shapes() {
        let bullish_candles = vec![
            Candle::new(ts(2026, 1, 2, 9, 0), 15.2, 15.8, 14.2, 15.0, 100.0),
            Candle::new(ts(2026, 1, 2, 9, 3), 14.2, 14.8, 13.2, 14.0, 110.0),
            Candle::new(ts(2026, 1, 2, 9, 6), 13.2, 13.8, 12.2, 13.0, 130.0),
            Candle::new(ts(2026, 1, 2, 9, 9), 12.2, 12.8, 11.2, 12.0, 120.0),
            Candle::new(ts(2026, 1, 2, 9, 12), 11.2, 11.8, 10.2, 11.0, 110.0),
            Candle::new(ts(2026, 1, 2, 9, 15), 10.2, 10.8, 9.2, 10.0, 115.0),
            Candle::new(ts(2026, 1, 2, 9, 18), 11.2, 11.8, 10.2, 11.0, 125.0),
            Candle::new(ts(2026, 1, 2, 9, 21), 10.7, 11.3, 9.7, 10.5, 150.0),
            Candle::new(ts(2026, 1, 2, 9, 24), 10.1, 10.2, 9.8, 10.0, 130.0),
            Candle::new(ts(2026, 1, 2, 9, 27), 10.9, 11.0, 10.0, 10.8, 120.0),
            Candle::new(ts(2026, 1, 2, 9, 30), 9.7, 9.7, 7.9, 9.5, 140.0),
            Candle::new(ts(2026, 1, 2, 9, 33), 10.7, 10.7, 9.7, 10.5, 135.0),
            Candle::new(ts(2026, 1, 2, 9, 36), 11.2, 11.8, 10.2, 11.0, 120.0),
        ];
        let bearish_candles = vec![
            Candle::new(ts(2026, 1, 3, 9, 0), 8.2, 8.8, 7.2, 8.0, 100.0),
            Candle::new(ts(2026, 1, 3, 9, 3), 9.2, 9.8, 8.2, 9.0, 110.0),
            Candle::new(ts(2026, 1, 3, 9, 6), 10.2, 10.8, 9.2, 10.0, 130.0),
            Candle::new(ts(2026, 1, 3, 9, 9), 11.2, 11.8, 10.2, 11.0, 120.0),
            Candle::new(ts(2026, 1, 3, 9, 12), 12.2, 12.8, 11.2, 12.0, 110.0),
            Candle::new(ts(2026, 1, 3, 9, 15), 13.2, 13.8, 12.2, 13.0, 115.0),
            Candle::new(ts(2026, 1, 3, 9, 18), 12.7, 13.3, 11.7, 12.5, 125.0),
            Candle::new(ts(2026, 1, 3, 9, 21), 13.1, 13.1, 12.7, 12.9, 150.0),
            Candle::new(ts(2026, 1, 3, 9, 24), 12.9, 13.5, 12.5, 12.7, 130.0),
            Candle::new(ts(2026, 1, 3, 9, 27), 13.3, 13.9, 12.9, 13.1, 120.0),
            Candle::new(ts(2026, 1, 3, 9, 30), 13.8, 13.8, 13.4, 13.6, 140.0),
            Candle::new(ts(2026, 1, 3, 9, 33), 13.0, 13.6, 12.0, 12.8, 135.0),
            Candle::new(ts(2026, 1, 3, 9, 36), 12.3, 12.9, 11.3, 12.1, 120.0),
        ];

        let bull = stochastic_divergence_bull(&bullish_candles, 3, 3, 1, 8);
        let bear = stochastic_divergence_bear(&bearish_candles, 3, 3, 1, 8);

        assert!(approx(bull[12], 1.0, 1e-9));
        assert!(approx(bear[12], 1.0, 1e-9));
    }

    #[test]
    fn adaptive_exit_switches_between_bull_and_normal_exit_modes() {
        let bull_candles: Vec<Candle> = (0..40)
            .map(|index| {
                let close = 100.0 + index as f64;
                Candle::new(
                    ts(2026, 1, 2, 9, index as u32),
                    close - 0.5,
                    close + 1.0,
                    close - 1.0,
                    close,
                    100.0,
                )
            })
            .collect();
        let bear_candles: Vec<Candle> = (0..40)
            .map(|index| {
                let close = 140.0 - index as f64;
                Candle::new(
                    ts(2026, 1, 3, 9, index as u32),
                    close + 0.5,
                    close + 1.0,
                    close - 1.0,
                    close,
                    100.0,
                )
            })
            .collect();

        let bull_mode =
            adaptive_exit_bull_mode(&bull_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bull_allow =
            adaptive_exit_allow_exit(&bull_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bull_trail_pct =
            adaptive_exit_trail_pct(&bull_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bull_trail_level =
            adaptive_exit_trail_level(&bull_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);

        let bear_mode =
            adaptive_exit_bull_mode(&bear_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bear_allow =
            adaptive_exit_allow_exit(&bear_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bear_trail_pct =
            adaptive_exit_trail_pct(&bear_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);
        let bear_trail_level =
            adaptive_exit_trail_level(&bear_candles, 5, 1, 10, 14, 3, 55.0, 2.0, 4.0, 80.0);

        assert!(approx(bull_mode[39], 1.0, 1e-9));
        assert!(approx(bull_allow[39], 0.0, 1e-9));
        assert!(approx(bull_trail_pct[39], 4.0, 1e-9));
        assert!(bull_trail_level[39] < bull_candles[39].high);

        assert!(approx(bear_mode[39], 0.0, 1e-9));
        assert!(approx(bear_allow[39], 1.0, 1e-9));
        assert!(approx(bear_trail_pct[39], 2.0, 1e-9));
        assert!(bear_trail_level[39] > bear_candles[39].high);
    }

    #[test]
    fn rust_indicators_match_shared_cross_runtime_golden_csv() {
        use std::collections::HashMap;
        use std::fs;
        use std::path::Path;

        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/indicator-parity");
        let csv = fs::read_to_string(fixture.join("ohlcv.csv")).expect("read parity OHLCV");
        let mut high = Vec::new();
        let mut low = Vec::new();
        let mut close = Vec::new();
        for line in csv.lines().skip(1) {
            let fields = line
                .split(',')
                .map(|field| field.parse::<f64>().expect("numeric OHLCV field"))
                .collect::<Vec<_>>();
            assert_eq!(fields.len(), 6, "fixture row must have six columns");
            high.push(fields[2]);
            low.push(fields[3]);
            close.push(fields[4]);
        }

        let macd_values = macd(&close, 12, 26, 9);
        let bands = bbands(&close, 20, 2.0);
        let (stoch_k, _) = stoch(&high, &low, &close, 14, 3);
        let mut series: HashMap<&str, Vec<f64>> = HashMap::new();
        series.insert("sma_10", sma(&close, 10));
        series.insert("ema_10", ema(&close, 10));
        series.insert("rsi_14", rsi(&close, 14));
        series.insert("atr_14", atr(&high, &low, &close, 14));
        series.insert("adx_14", adx(&high, &low, &close, 14));
        series.insert("macd", macd_values.macd);
        series.insert("macd_signal", macd_values.signal);
        series.insert("bb_upper_20", bands.upper);
        series.insert("bb_lower_20", bands.lower);
        series.insert("stoch_k_14", stoch_k);
        series.insert("roc_10", roc(&close, 10));

        let golden: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(fixture.join("expected.json")).expect("read parity golden"),
        )
        .expect("parse parity golden");
        let indices = golden["indices"]
            .as_array()
            .expect("golden indices")
            .iter()
            .map(|value| value.as_u64().expect("numeric index") as usize)
            .collect::<Vec<_>>();

        for (name, expected) in golden["values"].as_object().expect("golden values") {
            let actual = series
                .get(name.as_str())
                .expect("registered indicator series");
            for (position, expected_value) in expected
                .as_array()
                .expect("indicator golden array")
                .iter()
                .enumerate()
            {
                let value = actual[indices[position]];
                if expected_value.is_null() {
                    assert!(
                        value.is_nan(),
                        "{name}[{}] should be NaN, got {value}",
                        indices[position]
                    );
                } else {
                    let wanted = expected_value.as_f64().expect("numeric golden value");
                    assert!(
                        approx(value, wanted, 1e-9),
                        "{name}[{}] mismatch: got {value}, wanted {wanted}",
                        indices[position]
                    );
                }
            }
        }
    }

    fn golden_ohlcv() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let close: Vec<f64> = (0..40)
            .map(|i| 100.0 + i as f64 * 0.75 + ((i % 7) as f64 - 3.0) * 1.4)
            .collect();
        let high = close.iter().enumerate().map(|(i, c)| c + 1.5 + (i % 5) as f64 * 0.4).collect();
        let low = close.iter().enumerate().map(|(i, c)| c - 1.2 - (i % 4) as f64 * 0.3).collect();
        let volume = (0..40).map(|i| 1000.0 + i as f64 * 50.0).collect();
        (high, low, close, volume)
    }

    #[test]
    fn sma_and_vwma_recover_after_nan_exits_window() {
        let period = 3;
        let mut values: Vec<f64> = (0..10).map(|i| 10.0 + i as f64).collect();
        values[4] = f64::NAN;
        let out = sma(&values, period);
        for i in 2..10 {
            if (4..=6).contains(&i) {
                assert!(out[i].is_nan(), "sma[{i}] must be NaN while NaN is in window");
            } else {
                let expect = values[i - 2..=i].iter().sum::<f64>() / 3.0;
                assert!(approx(out[i], expect, 1e-12), "sma[{i}]={}", out[i]);
            }
        }
        let volume = vec![10.0; 10];
        let vw = vwma(&values, &volume, period);
        for i in 2..10 {
            if (4..=6).contains(&i) {
                assert!(vw[i].is_nan(), "vwma[{i}]");
            } else {
                let expect = values[i - 2..=i].iter().sum::<f64>() / 3.0;
                assert!(approx(vw[i], expect, 1e-12), "vwma[{i}]={}", vw[i]);
            }
        }
        // eom emits NaN on zero-volume bars; the SMA afterwards must recover.
        let (high, low, _, mut vol) = golden_ohlcv();
        vol[10] = 0.0;
        let e = eom(&high, &low, &vol, 5, 1e6);
        assert!(e[10..15].iter().all(|v| v.is_nan()));
        assert!(e[15].is_finite() && e[39].is_finite());
    }

    #[test]
    fn golden_vectors_bt_wts_formula_parity() {
        let (high, low, close, _volume) = golden_ohlcv();
        let n = 40;
        let eps = 1e-9;
        // Independent reference formulas.
        let ref_ema = |v: &[f64], p: usize| -> Vec<f64> {
            let k = 2.0 / (p as f64 + 1.0);
            let mut o = vec![f64::NAN; v.len()];
            o[p - 1] = v[..p].iter().sum::<f64>() / p as f64;
            for i in p..v.len() {
                o[i] = v[i] * k + o[i - 1] * (1.0 - k);
            }
            o
        };
        let mut tr = vec![0.0; n];
        tr[0] = high[0] - low[0];
        for i in 1..n {
            tr[i] = (high[i] - low[i])
                .max((high[i] - close[i - 1]).abs())
                .max((low[i] - close[i - 1]).abs());
        }
        let ref_atr = |p: usize| -> Vec<f64> {
            let mut o = vec![f64::NAN; n];
            o[p - 1] = tr[..p].iter().sum::<f64>() / p as f64;
            for i in p..n {
                o[i] = (o[i - 1] * (p as f64 - 1.0) + tr[i]) / p as f64;
            }
            o
        };
        let s10 = sma(&close, 10);
        let e12 = ema(&close, 12);
        let e26 = ema(&close, 26);
        let r12 = ref_ema(&close, 12);
        let r26 = ref_ema(&close, 26);
        let line: Vec<f64> = (25..n).map(|i| r12[i] - r26[i]).collect();
        let rsig = ref_ema(&line, 9);
        let m = macd(&close, 12, 26, 9);
        let at = atr(&high, &low, &close, 14);
        let ra = ref_atr(14);
        let kc = keltner(&high, &low, &close, 20, 2.0);
        let r20 = ref_ema(&close, 20);
        let ra20 = ref_atr(20);
        let vol = volatility_ind(&close, 10);
        let rets: Vec<f64> = (1..n).map(|i| (close[i] / close[i - 1] - 1.0) * 100.0).collect();
        let ref_vol = |i: usize| -> f64 {
            let w = &rets[i - 10..i]; // returns index j corresponds to bar j+1
            let mean = w.iter().sum::<f64>() / 10.0;
            (w.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 10.0).sqrt()
        };
        let ref_sma10 = |i: usize| close[i - 9..=i].iter().sum::<f64>() / 10.0;
        for &i in &[9usize, 39] {
            assert!(approx(s10[i], ref_sma10(i), eps));
        }
        for &i in &[25usize, 39] {
            assert!(approx(e12[i], r12[i], eps) && approx(e26[i], r26[i], eps));
        }
        for &i in &[33usize, 39] {
            let (l, sg) = (r12[i] - r26[i], rsig[i - 25]);
            assert!(approx(m.macd[i], l, eps));
            assert!(approx(m.signal[i], sg, eps));
            assert!(approx(m.hist[i], l - sg, eps));
        }
        for &i in &[13usize, 39] {
            assert!(approx(at[i], ra[i], eps));
        }
        for &i in &[19usize, 39] {
            assert!(approx(kc.middle[i], r20[i], eps));
            assert!(approx(kc.upper[i], r20[i] + 2.0 * ra20[i], eps));
            assert!(approx(kc.lower[i], r20[i] - 2.0 * ra20[i], eps));
        }
        for &i in &[10usize, 39] {
            assert!(approx(vol[i], ref_vol(i), eps), "vol[{i}]={} ref={}", vol[i], ref_vol(i));
        }
        println!(
            "GOLDEN sma10[9]={:.12} sma10[39]={:.12} ema12[39]={:.12} ema26[39]={:.12} \
macd[33]={:.12}/{:.12}/{:.12} macd[39]={:.12}/{:.12}/{:.12} atr14[13]={:.12} atr14[39]={:.12} \
kc20[19]={:.12}/{:.12}/{:.12} kc20[39]={:.12}/{:.12}/{:.12} vol10[10]={:.12} vol10[39]={:.12}",
            s10[9], s10[39], e12[39], e26[39],
            m.macd[33], m.signal[33], m.hist[33], m.macd[39], m.signal[39], m.hist[39],
            at[13], at[39],
            kc.middle[19], kc.upper[19], kc.lower[19], kc.middle[39], kc.upper[39], kc.lower[39],
            vol[10], vol[39]
        );
    }

    // ---- L2 #77 Slice A: session_vwap / slow stochastic / %B·bandwidth / supertrend direction / volume_ema·turnover ----

    /// 40 deterministic bars: 20 five-minute KR bars on 2026-12-07 then 20 on 2026-12-08.
    fn slice_a_candles() -> Vec<Candle> {
        let (high, low, close, volume) = golden_ohlcv();
        (0..40)
            .map(|i| {
                let (day, slot) = if i < 20 { (7, i) } else { (8, i - 20) };
                let at = ts(2026, 12, day, 9, 0) + slot as i64 * 300;
                Candle::new(at, close[i], high[i], low[i], close[i], volume[i])
            })
            .collect()
    }

    fn kr_ctx() -> crate::indicator_context::IndicatorEvalContext {
        crate::indicator_context::IndicatorEvalContext::new(
            crate::indicator_context::MarketTimezone::Kr,
            "5m",
        )
    }

    #[test]
    fn session_vwap_resets_each_kr_session_and_matches_golden() {
        let candles = slice_a_candles();
        let ctx = kr_ctx();
        let out = session_vwap_with_context(&candles, Some(&ctx));
        assert!(approx(out[0], 95.9, 1e-9));
        assert!(approx(out[19], 108.10638418079097, 1e-9));
        // Day 2 restarts: first bar equals its own typical price.
        let typical = (candles[20].high + candles[20].low + candles[20].close) / 3.0;
        assert!(approx(out[20], typical, 1e-9));
        assert!(approx(out[20], 119.3, 1e-9));
        assert!(approx(out[39], 122.70831649831649, 1e-9));
        // Default timezone (no ctx) is KR.
        assert_eq!(session_vwap_with_context(&candles, None), out);
    }

    #[test]
    fn session_vwap_us_rolls_at_20_00_et_and_zero_volume_is_nan() {
        let et = |y, m, d, h, mi| {
            crate::us_session::local_naive_to_epoch(
                NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, mi, 0).unwrap(),
            )
        };
        let ctx = crate::indicator_context::IndicatorEvalContext::new(
            crate::indicator_context::MarketTimezone::Us,
            "5m",
        );
        // EST (Dec) and EDT (Jul): 19:55 ET belongs to the old day, 20:00 ET starts the next.
        for (y, m, d0, d1) in [(2026, 12, 7, 8), (2026, 7, 6, 7)] {
            let candles = vec![
                Candle::new(et(y, m, d0, 19, 50), 10.0, 12.0, 8.0, 10.0, 100.0),
                Candle::new(et(y, m, d0, 19, 55), 10.0, 14.0, 10.0, 12.0, 100.0),
                Candle::new(et(y, m, d0, 20, 0), 20.0, 21.0, 19.0, 20.0, 50.0),
                Candle::new(et(y, m, d1, 9, 30), 30.0, 31.0, 29.0, 30.0, 0.0),
            ];
            let out = session_vwap_with_context(&candles, Some(&ctx));
            assert!(approx(out[0], 10.0, 1e-9));
            assert!(approx(out[1], 11.0, 1e-9)); // (10 + 12) / 2
            assert!(approx(out[2], 20.0, 1e-9)); // reset at 20:00 ET
            // Same US session as the 20:00 bar, zero extra volume keeps the average.
            assert!(approx(out[3], 20.0, 1e-9));
            // A session that has only zero volume so far is NaN.
            let zero = vec![Candle::new(et(y, m, d0, 9, 30), 5.0, 6.0, 4.0, 5.0, 0.0)];
            assert!(session_vwap_with_context(&zero, Some(&ctx))[0].is_nan());
        }
    }

    #[test]
    fn stoch_slow_is_backward_compatible_and_supports_free_d_period() {
        let (high, low, close, _) = golden_ohlcv();
        let (k_fast, d_fast) = stoch(&high, &low, &close, 14, 3);
        let (k1, d1) = stoch_slow(&high, &low, &close, 14, 3, 1);
        for i in 0..40 {
            assert_eq!(k_fast[i].to_bits(), k1[i].to_bits());
            assert_eq!(d_fast[i].to_bits(), d1[i].to_bits());
        }
        assert!(approx(d_fast[39], 73.47337006427921, 1e-9));
        // Slow %K = SMA3(fast %K), %D = SMA5(slow %K).
        let (sk, sd) = stoch_slow(&high, &low, &close, 14, 5, 3);
        assert!(sk[14].is_nan());
        assert!(approx(sk[15], 63.943609925692556, 1e-9));
        assert!(approx(sk[39], 73.47337006427921, 1e-9));
        assert!(approx(sd[19], 69.26658507422927, 1e-9));
        assert!(approx(sd[39], 66.00411568963946, 1e-9));
        // d_period=2 must not be clamped up to 3.
        let (_, d2) = stoch_slow(&high, &low, &close, 14, 2, 1);
        assert!(approx(d2[14], 68.25873913922003, 1e-9));
        assert!(approx(d2[39], 78.96005509641878, 1e-9));
    }

    #[test]
    fn bb_percent_b_and_bandwidth_match_golden_and_flat_is_nan() {
        let (_, _, close, _) = golden_ohlcv();
        let pb = bb_percent_b(&close, 20, 2.0);
        let bw = bb_bandwidth(&close, 20, 2.0);
        assert!(pb[18].is_nan() && bw[18].is_nan());
        assert!(approx(pb[19], 0.9512946151357584, 1e-9));
        assert!(approx(pb[39], 0.9206229402517048, 1e-9));
        assert!(approx(bw[19], 21.00511004851933, 1e-9));
        assert!(approx(bw[39], 16.88764852597174, 1e-9));
        let b = bbands(&close, 20, 2.0);
        assert!(approx(pb[39], (close[39] - b.lower[39]) / (b.upper[39] - b.lower[39]), 1e-12));
        let flat = vec![10.0; 25];
        assert!(bb_percent_b(&flat, 20, 2.0)[24].is_nan());
        assert!(approx(bb_bandwidth(&flat, 20, 2.0)[24], 0.0, 1e-12));
        let zero_mid = vec![0.0; 25];
        assert!(bb_bandwidth(&zero_mid, 20, 2.0)[24].is_nan());
    }

    #[test]
    fn supertrend_direction_tracks_trend_and_keeps_value_bit_identical() {
        let candles = slice_a_candles();
        let value = supertrend(&candles, 10, 3.0);
        let dir = supertrend_direction(&candles, 10, 3.0);
        let (v2, d2) = supertrend_components(&candles, 10, 3.0);
        for i in 0..40 {
            assert_eq!(value[i].to_bits(), v2[i].to_bits());
            assert_eq!(dir[i].to_bits(), d2[i].to_bits());
        }
        assert!(dir[..9].iter().all(|d| d.is_nan()));
        // Golden: downtrend until bar 25, flips to uptrend at bar 26.
        assert_eq!((dir[9], dir[25], dir[26], dir[39]), (-1.0, -1.0, 1.0, 1.0));
        assert!(approx(value[9], 120.805, 1e-9));
        assert!(approx(value[26], 107.69717907921529, 1e-9));
        assert!(approx(value[39], 115.60635505219973, 1e-9));
        assert!(dir[9..].iter().all(|d| *d == 1.0 || *d == -1.0));
        // Uptrend line sits at/below the close, downtrend line at/above it.
        for i in 9..40 {
            if dir[i] > 0.0 {
                assert!(value[i] <= candles[i].close + 1e-9);
            } else {
                assert!(value[i] >= candles[i].close - 1e-9);
            }
        }
        // Rising then falling series flips +1 -> -1.
        let mut bars = Vec::new();
        for i in 0..30 {
            let c = if i < 15 { 100.0 + i as f64 * 2.0 } else { 128.0 - (i - 14) as f64 * 4.0 };
            bars.push(Candle::new(i as i64, c, c + 1.0, c - 1.0, c, 1.0));
        }
        let d = supertrend_direction(&bars, 5, 1.0);
        assert_eq!(d[14], 1.0);
        assert_eq!(d[29], -1.0);
    }

    #[test]
    fn slice_a_indicators_resolve_end_to_end_through_map_and_dsl() {
        use crate::dsl::{resolve_series_with_context, Operand};
        use serde_json::Value;
        use std::collections::BTreeMap;
        let candles = slice_a_candles();
        let ctx = kr_ctx();
        let run = |id: &str, output: &str, params: &[(&str, f64)]| -> Vec<f64> {
            let map: BTreeMap<String, Value> =
                params.iter().map(|(k, v)| (k.to_string(), Value::from(*v))).collect();
            let resolved = crate::indicator_map::resolve_indicator(id, output, &map)
                .unwrap_or_else(|| panic!("{id}/{output} must resolve"));
            let op = Operand::Indicator { name: resolved.name, params: resolved.params };
            resolve_series_with_context(&op, &candles, Some(&ctx))
        };
        // Free %D period (previously clamped to >= 3) and Slow %K through the DSL.
        let d2 = run("stochastic", "d", &[("k_period", 14.0), ("d_period", 2.0)]);
        assert!(approx(d2[14], 68.25873913922003, 1e-9));
        assert!(approx(d2[39], 78.96005509641878, 1e-9));
        let sk = run("stochastic", "k", &[("k_period", 14.0), ("d_period", 5.0), ("smooth_k", 3.0)]);
        assert!(approx(sk[15], 63.943609925692556, 1e-9));
        let sd = run("stochastic", "d", &[("k_period", 14.0), ("d_period", 5.0), ("smooth_k", 3.0)]);
        assert!(approx(sd[39], 66.00411568963946, 1e-9));
        // Default stochastic is unchanged Fast 14/3.
        let d_default = run("stochastic", "d", &[]);
        assert!(approx(d_default[39], 73.47337006427921, 1e-9));

        let sv = run("session_vwap", "value", &[]);
        assert!(approx(sv[20], 119.3, 1e-9));
        assert!(approx(sv[39], 122.70831649831649, 1e-9));
        let pb = run("bollinger", "percent_b", &[]);
        assert!(approx(pb[39], 0.9206229402517048, 1e-9));
        let bw = run("bollinger", "bandwidth", &[]);
        assert!(approx(bw[39], 16.88764852597174, 1e-9));
        let dir = run("supertrend", "direction", &[]);
        assert_eq!((dir[25], dir[26]), (-1.0, 1.0));
        let ve = run("volume_ema", "value", &[("period", 10.0)]);
        assert!(approx(ve[39], 2725.0, 1e-9));
        let t5 = run("turnover", "value", &[("period", 5.0)]);
        assert!(approx(t5[39], 360312.5, 1e-9));
        // Native aliases route back through the same map.
        assert!(crate::indicator_map::resolve_indicator("bb_percent_b", "value", &BTreeMap::new()).is_some());
        assert!(crate::indicator_map::resolve_indicator("supertrend_direction", "value", &BTreeMap::new()).is_some());
    }

    pub(crate) fn investor_flow_golden_rows() -> Vec<crate::graph_runtime::model::RuntimeInvestorFlowRow> {
        let dates = ["20260601","20260602","20260603","20260604","20260605","20260608","20260609","20260610","20260611","20260612"];
        let f = [100.0,-50.0,200.0,300.0,400.0,-10.0,50.0,60.0,70.0,80.0];
        let fq = [1000.0,-500.0,2000.0,3000.0,4000.0,-100.0,500.0,600.0,700.0,800.0];
        let i = [-20.0,40.0,50.0,-30.0,10.0,20.0,30.0,-5.0,15.0,25.0];
        let r = [-80.0,10.0,-250.0,-270.0,-410.0,-10.0,-80.0,-55.0,-85.0,-105.0];
        (0..10).map(|k| crate::graph_runtime::model::RuntimeInvestorFlowRow {
            date: dates[k].to_string(), foreign_amount: f[k], foreign_qty: fq[k],
            inst_amount: i[k], inst_qty: i[k] * 10.0, retail_amount: r[k], retail_qty: r[k] * 10.0,
        }).collect()
    }

    #[test]
    fn investor_flow_indicators_match_golden_and_never_see_the_future() {
        let rows = investor_flow_golden_rows();
        let kst = |d: &str, hhmm: &str| crate::candle_time::kst_naive_to_epoch(
            chrono::NaiveDateTime::parse_from_str(&format!("{d}{hhmm}"), "%Y%m%d%H%M").unwrap());
        // Production daily/period labels are 00:00 UTC of the bar's date.
        let utc = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y%m%d").unwrap()
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let daily: Vec<Candle> = rows.iter().map(|r| Candle::new(utc(&r.date), 1.0, 1.0, 1.0, 1.0, 1.0)).collect();
        let v1 = investor_flow_indicator_series(&daily, false, &rows, "foreign_net_buy", 1);
        assert_eq!(v1[9], 80.0);
        let v3 = investor_flow_indicator_series(&daily, false, &rows, "foreign_net_buy", 3);
        assert!(v3[1].is_nan());
        assert_eq!(v3[9], 210.0);
        assert_eq!(investor_flow_indicator_series(&daily, false, &rows, "foreign_net_buy_qty", 3)[9], 2100.0);
        let cd = investor_flow_indicator_series(&daily, false, &rows, "foreign_net_buy_consecutive", 1);
        assert_eq!((cd[4], cd[5], cd[9]), (3.0, 0.0, 4.0));
        assert_eq!(investor_flow_indicator_series(&daily, false, &rows, "inst_net_buy", 1)[9], 25.0);
        assert_eq!(investor_flow_indicator_series(&daily, false, &rows, "retail_net_buy", 1)[9], -105.0);
        // Intraday: before 15:40 KST only the previous published day is visible.
        let intra = [Candle::new(kst("20260612", "1000"), 1.0, 1.0, 1.0, 1.0, 1.0),
            Candle::new(kst("20260612", "1539"), 1.0, 1.0, 1.0, 1.0, 1.0),
            Candle::new(kst("20260612", "1540"), 1.0, 1.0, 1.0, 1.0, 1.0),
            Candle::new(kst("20260612", "1545"), 1.0, 1.0, 1.0, 1.0, 1.0)];
        let v = investor_flow_indicator_series(&intra, true, &rows, "foreign_net_buy", 1);
        assert_eq!(v, vec![70.0, 70.0, 80.0, 80.0]);
        let c = investor_flow_indicator_series(&intra, true, &rows, "foreign_net_buy_consecutive", 1);
        assert_eq!(c, vec![3.0, 3.0, 4.0, 4.0]);
        // No visible row (before the first date) and a NaN field stay NaN.
        let early = [Candle::new(kst("20260601", "1000"), 1.0, 1.0, 1.0, 1.0, 1.0)];
        assert!(investor_flow_indicator_series(&early, true, &rows, "foreign_net_buy", 1)[0].is_nan());
        let mut nan_rows = rows.clone();
        nan_rows[9].foreign_amount = f64::NAN;
        assert!(investor_flow_indicator_series(&daily, false, &nan_rows, "foreign_net_buy_consecutive", 1)[9].is_nan());
        // Map + warmup wiring.
        let map: std::collections::BTreeMap<String, serde_json::Value> = [("period".to_string(), serde_json::json!(3))].into();
        let q = crate::indicator_map::resolve_indicator("foreign_net_buy", "qty", &map).unwrap();
        assert_eq!((q.name.as_str(), q.params.clone()), ("foreign_net_buy_qty", vec![3.0]));
        let c = crate::indicator_map::resolve_indicator("retail_net_buy", "consecutive_days", &map).unwrap();
        assert_eq!(c.name, "retail_net_buy_consecutive");
        assert_eq!(crate::c1_preparation::requirements::native("inst_net_buy", &[3.0], 0).unwrap().bars, 3);
    }

    #[test]
    fn investor_flow_daily_bars_use_utc_date_and_never_see_the_next_day() {
        let row = |date: &str, amount: f64| crate::graph_runtime::model::RuntimeInvestorFlowRow {
            date: date.to_string(), foreign_amount: amount, foreign_qty: amount,
            inst_amount: 0.0, inst_qty: 0.0, retail_amount: 0.0, retail_qty: 0.0,
        };
        // A daily base read under an intraday clock is shifted to 16:00 UTC
        // (= next day 01:00 KST). It must still be labeled with its own date.
        let shifted = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y%m%d").unwrap()
            .and_hms_opt(16, 0, 0).unwrap().and_utc().timestamp();
        let bar_1210 = Candle::new(shifted("20261210"), 1.0, 1.0, 1.0, 1.0, 1.0);
        // Only the next day's flow exists: 2026-12-10 must not see 2026-12-11.
        let future_only = vec![row("20261211", 999.0)];
        assert!(investor_flow_indicator_series(&[bar_1210], false, &future_only, "foreign_net_buy", 1)[0].is_nan());
        // With both days, 2026-12-10 reads 100.0 and 2026-12-11 reads 999.0.
        let both = vec![row("20261210", 100.0), row("20261211", 999.0)];
        let bars = [bar_1210, Candle::new(shifted("20261211"), 1.0, 1.0, 1.0, 1.0, 1.0)];
        assert_eq!(investor_flow_indicator_series(&bars, false, &both, "foreign_net_buy", 1), vec![100.0, 999.0]);
        // The unshifted 00:00 UTC daily label is the same date too.
        let original = Candle::new(chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(), 1.0, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(investor_flow_indicator_series(&[original], false, &both, "foreign_net_buy", 1), vec![100.0]);
    }

    #[test]
    fn slice_a_requirement_warmups() {
        use crate::c1_preparation::requirements::native;
        let bars = |name: &str, params: &[f64]| native(name, params, 0).unwrap().bars;
        assert_eq!(bars("stoch_k", &[14.0]), 14);
        assert_eq!(bars("stoch_d", &[14.0]), 16); // k + (default d=3) - 1, unchanged
        assert_eq!(bars("stoch_d", &[14.0, 2.0, 1.0]), 15); // d_period=2 is no longer raised to 3
        assert_eq!(bars("stoch_d", &[14.0, 5.0, 3.0]), 14 + 2 + 4);
        assert_eq!(bars("stoch_k", &[14.0, 5.0, 3.0]), 16);
        assert_eq!(bars("session_vwap", &[]), 1);
        assert_eq!(bars("bb_percent_b", &[20.0, 2.0]), 20);
        assert_eq!(bars("volume_ema", &[10.0]), 10);
        assert_eq!(bars("turnover", &[5.0]), 5);
        assert_eq!(bars("supertrend_direction", &[10.0, 3.0]), 10);
        assert!(native("stoch_d", &[14.0, 0.0, 1.0], 0).is_err());
        assert!(native("stoch_k", &[14.0, 3.0, 0.0], 0).is_err());
    }

    #[test]
    fn volume_ema_and_turnover_match_golden() {
        let candles = slice_a_candles();
        let volume: Vec<f64> = candles.iter().map(|c| c.volume).collect();
        let ve = volume_ema(&volume, 10);
        assert!(ve[8].is_nan());
        assert!(approx(ve[9], 1225.0, 1e-9));
        assert!(approx(ve[39], 2725.0, 1e-9));
        let t1 = turnover(&candles, 1);
        let t5 = turnover(&candles, 5);
        assert!(approx(t1[0], 95800.0, 1e-9));
        assert!(approx(t1[39], 385417.5, 1e-9));
        assert!(t5[3].is_nan());
        assert!(approx(t5[4], 110325.0, 1e-9));
        assert!(approx(t5[39], 360312.5, 1e-9));
        assert!(turnover(&candles, 0).iter().all(|v| v.is_nan()));
    }

}

#[cfg(test)]
mod ema_distance_pct_tests {
    use super::ema_distance_pct;

    #[test]
    fn ema_distance_pct_is_zero_on_flat_series() {
        let close = vec![100.0, 100.0, 100.0, 100.0, 100.0];
        let values = ema_distance_pct(&close, 3);
        assert!(values[4].abs() < 1e-9);
    }

    #[test]
    fn ema_distance_pct_turns_positive_above_ema() {
        let close = vec![100.0, 100.0, 100.0, 110.0];
        let values = ema_distance_pct(&close, 3);
        assert!(values[3] > 4.0);
        assert!(values[3] < 5.0);
    }
}

#[cfg(test)]
mod sar_tests {
    use super::{sar, Candle};

    fn candle(open: f64, high: f64, low: f64, close: f64) -> Candle {
        Candle {
            ts: chrono::Utc::now().timestamp(),
            open,
            high,
            low,
            close,
            volume: 0.0,
        }
    }

    #[test]
    fn sar_stays_below_price_on_simple_uptrend() {
        let candles = vec![
            candle(100.0, 101.0, 99.5, 100.8),
            candle(100.8, 102.0, 100.2, 101.7),
            candle(101.7, 103.0, 101.0, 102.8),
            candle(102.8, 104.0, 102.2, 103.6),
            candle(103.6, 105.0, 103.1, 104.7),
        ];
        let values = sar(&candles, 0.02, 0.02, 0.2);
        assert!(values[4].is_finite());
        assert!(values[4] < candles[4].close);
    }

}

#[cfg(test)]
mod structural_count_tests {
    use super::{higher_low_count, lower_high_count, Candle};

    fn candle(high: f64, low: f64) -> Candle {
        Candle {
            ts: chrono::Utc::now().timestamp(),
            open: (high + low) / 2.0,
            high,
            low,
            close: (high + low) / 2.0,
            volume: 0.0,
        }
    }

    #[test]
    fn lower_high_count_counts_descending_high_structure() {
        let candles = vec![
            candle(10.0, 8.0),
            candle(9.5, 8.1),
            candle(9.0, 8.2),
            candle(8.7, 8.3),
            candle(8.5, 8.4),
        ];
        let values = lower_high_count(&candles, 4, 1);
        assert_eq!(values[4], 3.0);
    }

    #[test]
    fn higher_low_count_counts_rising_low_structure() {
        let candles = vec![
            candle(10.0, 8.0),
            candle(9.8, 8.2),
            candle(9.6, 8.4),
            candle(9.4, 8.6),
            candle(9.2, 8.8),
        ];
        let values = higher_low_count(&candles, 4, 1);
        assert_eq!(values[4], 3.0);
    }
    #[test]
    fn uncover_c72_macd_shared_c1_window_readiness_and_right_confirmation() {
        use crate::indicators::{macd_divergence_bull, macd_divergence_bear};
        let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../../contracts/strategy/macd-divergence-c1.json")).unwrap();
        let prices=fixture["prices"].as_array().unwrap().iter().map(|v|v.as_f64().unwrap()).collect::<Vec<_>>();
        let bull=macd_divergence_bull(&prices,12,26,9,3,20);
        let bear=macd_divergence_bear(&prices,12,26,9,3,20);
        for i in 0..prices.len() {
            for (name,values) in [("bull",&bull),("bear",&bear)] {
                let expected=&fixture[name][i];
                if expected.is_null(){assert!(values[i].is_nan(),"{name} must be unavailable at {i}");}
                else {assert_eq!(values[i],expected.as_f64().unwrap(),"{name} at {i}");}
            }
            let prefix=macd_divergence_bull(&prices[..=i],12,26,9,3,20);
            assert!(bull[i].to_bits()==prefix[i].to_bits(),"future data changed index {i}");
        }
        assert_eq!(bull[60],0.);assert_eq!(bull[61],0.);assert_eq!(bull[62],0.);assert_eq!(bull[63],1.);
        for case in fixture["requirements_cases"].as_array().unwrap() {
            let p=&case["params"];
            let bars=crate::c1_preparation::requirements::macd_divergence(p["lookback_bars"].as_u64().unwrap(),p["pivot_span"].as_u64().unwrap(),p["fast"].as_u64().unwrap().max(p["slow"].as_u64().unwrap())-1).unwrap();
            assert_eq!(bars,case["bars"].as_u64().unwrap());
        }
    }

}

#[cfg(test)]
mod exact_macd_contract_edges {
    pub(super) fn assert_case(case: &serde_json::Value) {
        use crate::indicators::{macd,macd_divergence_bull,macd_divergence_bear};
        let p=&case["params"];
        let number=|key:&str|p[key].as_u64().unwrap() as usize;
        let prices=case["prices"].as_array().unwrap().iter().map(|v|v.as_f64().unwrap()).collect::<Vec<_>>();
        let (fast,slow,signal,span,lookback)=(number("fast"),number("slow"),number("signal"),number("pivot_span"),number("lookback_bars"));
        let required=crate::c1_preparation::requirements::macd_divergence(lookback as u64,span as u64,(fast.max(slow)-1) as u64).unwrap();
        assert_eq!(required,case["required_bars"].as_u64().unwrap());
        let line=macd(&prices,fast,slow,signal).macd;
        let bull=macd_divergence_bull(&prices,fast,slow,signal,span,lookback);
        let bear=macd_divergence_bear(&prices,fast,slow,signal,span,lookback);
        assert_eq!(bull.iter().position(|v|v.is_finite()),Some(case["first_ready_index"].as_u64().unwrap() as usize));
        for i in 0..prices.len() {
            if let Some(expected)=case["macd_line"][i].as_f64() {assert!((line[i]-expected).abs()<1e-10);} else {assert!(line[i].is_nan());}
            for (name,values) in [("bull",&bull),("bear",&bear)] {
                if let Some(expected)=case[name][i].as_f64() {assert_eq!(values[i],expected,"{} {name} {i}",case["id"]);} else {assert!(values[i].is_nan(),"{} {name} {i}",case["id"]);}
            }
        }
    }
    #[test]
    fn d14_exact_lookback_one_and_two_are_missing_then_no_divergence() {
        let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../../contracts/strategy/macd-divergence-c1.json")).unwrap();
        for id in ["lookback_one","lookback_two"] {
            let case=fixture["edge_cases"].as_array().unwrap().iter().find(|c|c["id"]==id).unwrap();
            assert_case(case);
            let first=case["first_ready_index"].as_u64().unwrap() as usize;
            assert!(case["bull"][first-1].is_null());
            assert_eq!(case["bull"][first],0.);
        }
    }
}

#[cfg(test)]
mod macd_bear_and_price_context_contract {
    #[test]
    fn c72_shared_bear_positive_and_two_s_plus_one_readiness_boundary() {
        let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../../contracts/strategy/macd-divergence-c1.json")).unwrap();
        let cases=fixture["edge_cases"].as_array().unwrap();
        let bear=cases.iter().find(|c|c["id"]=="bear_small_positive").unwrap();
        super::exact_macd_contract_edges::assert_case(bear);
        assert_eq!(bear["bear"][12],1.);
        let proof=&bear["confirmation_evidence"];
        assert!(proof["right_price"].as_f64().unwrap()>proof["left_price"].as_f64().unwrap());
        assert!(proof["right_line"].as_f64().unwrap()<proof["left_line"].as_f64().unwrap());
        let span=cases.iter().find(|c|c["id"]=="span_context_boundary").unwrap();
        super::exact_macd_contract_edges::assert_case(span);
        assert_eq!(span["required_bars"],7);
        assert!(span["bull"][5].is_null());assert_eq!(span["bull"][6],0.);
        assert!(span["bear"][5].is_null());assert_eq!(span["bear"][6],0.);
    }
}
