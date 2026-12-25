    use super::*;
    use crate::ls_rest::parse_g3203_candles;

    /// 2026-08-07 AAPL 1분봉(실측) — 경계 구간만. 원문 라벨은 **구간 끝**이다.
    const G3203_AAPL_20260807_1M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260806", "loctime": "200100", "open": 312.69, "high": 312.73, "low": 312.48, "close": 312.73, "exevol": 114, "amount": 0},
  {"date": "20260806", "loctime": "200200", "open": 312.43, "high": 312.69, "low": 312.43, "close": 312.68, "exevol": 65, "amount": 0},
  {"date": "20260806", "loctime": "200300", "open": 312.65, "high": 312.68, "low": 312.61, "close": 312.66, "exevol": 71, "amount": 0},
  {"date": "20260806", "loctime": "235700", "open": 312.17, "high": 312.17, "low": 312.17, "close": 312.17, "exevol": 11, "amount": 0},
  {"date": "20260806", "loctime": "235900", "open": 312.17, "high": 312.17, "low": 312.17, "close": 312.17, "exevol": 11, "amount": 0},
  {"date": "20260807", "loctime": "000000", "open": 312.17, "high": 312.24, "low": 312.17, "close": 312.24, "exevol": 12, "amount": 0},
  {"date": "20260807", "loctime": "000100", "open": 312.2, "high": 312.2, "low": 312.2, "close": 312.2, "exevol": 1, "amount": 0},
  {"date": "20260807", "loctime": "000200", "open": 312.22, "high": 312.22, "low": 312.16, "close": 312.16, "exevol": 20, "amount": 0},
  {"date": "20260807", "loctime": "000300", "open": 312.15, "high": 312.15, "low": 312.15, "close": 312.15, "exevol": 2, "amount": 0},
  {"date": "20260807", "loctime": "000400", "open": 312.17, "high": 312.17, "low": 312.15, "close": 312.15, "exevol": 32, "amount": 0},
  {"date": "20260807", "loctime": "000500", "open": 312.15, "high": 312.15, "low": 312.15, "close": 312.15, "exevol": 4, "amount": 0},
  {"date": "20260807", "loctime": "032000", "open": 312.29, "high": 312.29, "low": 312.2, "close": 312.2, "exevol": 203, "amount": 0},
  {"date": "20260807", "loctime": "040100", "open": 312.59, "high": 312.65, "low": 311.9, "close": 311.9, "exevol": 1014, "amount": 0},
  {"date": "20260807", "loctime": "040200", "open": 312.17, "high": 313, "low": 311.82, "close": 312.32, "exevol": 12272, "amount": 0},
  {"date": "20260807", "loctime": "040300", "open": 312.34, "high": 312.41, "low": 312.17, "close": 312.2523, "exevol": 3468, "amount": 0},
  {"date": "20260807", "loctime": "092400", "open": 311.44, "high": 311.47, "low": 311.4, "close": 311.4, "exevol": 410, "amount": 0},
  {"date": "20260807", "loctime": "092500", "open": 311.42, "high": 311.655, "low": 311.39, "close": 311.58, "exevol": 899, "amount": 0},
  {"date": "20260807", "loctime": "092600", "open": 311.49, "high": 312.01, "low": 311.49, "close": 312, "exevol": 294, "amount": 0},
  {"date": "20260807", "loctime": "092700", "open": 312.15, "high": 312.15, "low": 311.45, "close": 311.85, "exevol": 1013, "amount": 0},
  {"date": "20260807", "loctime": "092800", "open": 312.09, "high": 312.09, "low": 311.35, "close": 311.8, "exevol": 2653, "amount": 0},
  {"date": "20260807", "loctime": "092900", "open": 311.94, "high": 311.94, "low": 311.37, "close": 311.65, "exevol": 595, "amount": 0},
  {"date": "20260807", "loctime": "093000", "open": 311.65, "high": 311.72, "low": 311.49, "close": 311.55, "exevol": 944, "amount": 0},
  {"date": "20260807", "loctime": "093100", "open": 311.37, "high": 313.42, "low": 311.135, "close": 312.7, "exevol": 56235, "amount": 0},
  {"date": "20260807", "loctime": "093200", "open": 312.7, "high": 313.81, "low": 312.66, "close": 313.69, "exevol": 31851, "amount": 0},
  {"date": "20260807", "loctime": "093300", "open": 313.61, "high": 313.7, "low": 313.01, "close": 313.35, "exevol": 20147, "amount": 0},
  {"date": "20260807", "loctime": "155500", "open": 313.57, "high": 313.595, "low": 313.22, "close": 313.5, "exevol": 22816, "amount": 0},
  {"date": "20260807", "loctime": "155600", "open": 313.5, "high": 314.18, "low": 313.5, "close": 314.12, "exevol": 54698, "amount": 0},
  {"date": "20260807", "loctime": "155700", "open": 314.11, "high": 314.11, "low": 313.835, "close": 313.89, "exevol": 35945, "amount": 0},
  {"date": "20260807", "loctime": "155800", "open": 313.88, "high": 313.975, "low": 313.79, "close": 313.86, "exevol": 37604, "amount": 0},
  {"date": "20260807", "loctime": "155900", "open": 313.86, "high": 313.86, "low": 313.65, "close": 313.67, "exevol": 49215, "amount": 0},
  {"date": "20260807", "loctime": "160000", "open": 313.67, "high": 313.76, "low": 313.33, "close": 313.37, "exevol": 74588, "amount": 0},
  {"date": "20260807", "loctime": "160100", "open": 313.37, "high": 313.58, "low": 313.22, "close": 313.44, "exevol": 35699, "amount": 0},
  {"date": "20260807", "loctime": "160200", "open": 313.3853, "high": 313.5, "low": 313.3853, "close": 313.3976, "exevol": 540, "amount": 0},
  {"date": "20260807", "loctime": "160300", "open": 313.3666, "high": 313.38, "low": 313.1568, "close": 313.25, "exevol": 405, "amount": 0},
  {"date": "20260807", "loctime": "175900", "open": 313.06, "high": 313.15, "low": 313.06, "close": 313.15, "exevol": 7, "amount": 0},
  {"date": "20260807", "loctime": "180000", "open": 313.15, "high": 313.15, "low": 313.04, "close": 313.04, "exevol": 6, "amount": 0}
]}"#;

    /// 같은 날 같은 종목의 **3분봉**(실측) — 경계 구간만. ncnt>1 격자 검증용이다.
    const G3203_AAPL_20260807_3M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260807", "loctime": "092100", "open": 311.6, "high": 311.6628, "low": 311.4463, "close": 311.45, "exevol": 3027, "amount": 0},
  {"date": "20260807", "loctime": "092400", "open": 311.41, "high": 311.4929, "low": 311.4, "close": 311.4, "exevol": 826, "amount": 0},
  {"date": "20260807", "loctime": "092700", "open": 311.42, "high": 312.15, "low": 311.39, "close": 311.85, "exevol": 2206, "amount": 0},
  {"date": "20260807", "loctime": "093000", "open": 312.09, "high": 312.09, "low": 311.35, "close": 311.55, "exevol": 4192, "amount": 0},
  {"date": "20260807", "loctime": "093300", "open": 311.37, "high": 313.81, "low": 311.135, "close": 313.35, "exevol": 108233, "amount": 0},
  {"date": "20260807", "loctime": "093600", "open": 313.35, "high": 313.58, "low": 312.84, "close": 313.22, "exevol": 42216, "amount": 0},
  {"date": "20260807", "loctime": "093900", "open": 313.22, "high": 313.35, "low": 312.31, "close": 312.52, "exevol": 29227, "amount": 0},
  {"date": "20260807", "loctime": "094200", "open": 312.5, "high": 312.5, "low": 311.175, "close": 311.21, "exevol": 32085, "amount": 0},
  {"date": "20260807", "loctime": "155100", "open": 313.175, "high": 313.195, "low": 312.95, "close": 313.045, "exevol": 53877, "amount": 0},
  {"date": "20260807", "loctime": "155400", "open": 313.045, "high": 313.57, "low": 312.93, "close": 313.57, "exevol": 71375, "amount": 0},
  {"date": "20260807", "loctime": "155700", "open": 313.57, "high": 314.18, "low": 313.22, "close": 313.89, "exevol": 113459, "amount": 0},
  {"date": "20260807", "loctime": "160000", "open": 313.88, "high": 313.975, "low": 313.33, "close": 313.37, "exevol": 161407, "amount": 0},
  {"date": "20260807", "loctime": "160300", "open": 313.37, "high": 313.58, "low": 313.1568, "close": 313.25, "exevol": 36644, "amount": 0},
  {"date": "20260807", "loctime": "160600", "open": 313.2633, "high": 313.33, "low": 313.06, "close": 313.09, "exevol": 1700, "amount": 0},
  {"date": "20260807", "loctime": "160900", "open": 313.06, "high": 313.25, "low": 312.96, "close": 313.21, "exevol": 5083, "amount": 0}
]}"#;

    /// **합성 픽스처**(실측 아님). 2026 년 DST 전환일 전후의 라벨만 필요해서 만든
    /// 것이고, OHLCV 는 자리 채움 값이다 — 이 봉들이 실제로 존재한다고 주장하지
    /// 않는다. 검증 대상은 순전히 시계 산술이다:
    /// - 2026-03-06(금, EST) / 2026-03-09(월, EDT): 같은 벽시계가 다른 epoch 로 간다
    /// - 2026-03-08 03:00(봄 갭 직후): 그 1분 전은 02:59 가 아니라 **01:59 EST** 다
    /// - 2026-11-01 02:00(가을 중복 직후): 그 1분 전은 01:59 **EST**(두 번째 통과)다
    const G3203_DST_EDGES_1M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260306", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260308", "loctime": "030000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260309", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20261101", "loctime": "020000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0}
]}"#;

    /// 픽스처 → LS 원문 라벨 그대로의 봉(= 수정 전 상태).
    fn raw_bars(fixture: &str) -> Vec<OverseasCandle> {
        let payload: Value = serde_json::from_str(fixture).expect("픽스처 JSON");
        let bars = parse_g3203_candles(&payload);
        assert!(!bars.is_empty(), "픽스처가 비었다");
        bars
    }

    /// 픽스처 → 이 모듈 규약(구간 시작 라벨)으로 되돌린 봉.
    fn relabeled(fixture: &str, ncnt: u32) -> Vec<OverseasCandle> {
        let mut bars = raw_bars(fixture);
        relabel_minute_bars_to_interval_start(&mut bars, ncnt);
        bars
    }

    fn find(bars: &[OverseasCandle], date: &str, time: &str) -> OverseasCandle {
        bars.iter()
            .find(|c| c.local_date == date && c.local_time == time)
            .unwrap_or_else(|| panic!("{date} {time} 봉이 없다"))
            .clone()
    }

    fn first_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
        bars.iter()
            .find(|c| c.session == Some(code))
            .unwrap_or_else(|| panic!("{code} 봉이 없다"))
            .clone()
    }

    fn last_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
        bars.iter()
            .filter(|c| c.session == Some(code))
            .next_back()
            .unwrap_or_else(|| panic!("{code} 봉이 없다"))
            .clone()
    }

    /// **가드**: LS 파서는 원문(끝 라벨)을 무보정으로 옮긴다.
    ///
    /// 이 테스트가 실패한다면 `ls_rest::parse_g3203_candles` 가 몰래 같은 보정을
    /// 시작했다는 뜻이고, 그러면 이 모듈의 relabel 과 겹쳐 **두 주기만큼** 밀린다.
    /// 동시에 이 테스트는 "수정 전 코드가 무엇을 하고 있었는가"의 기록이기도 하다 —
    /// 개장 물량(56,235)이 09:31 봉에, 종가 크로스(74,588)가 16:00 봉에 있고
    /// 그 라벨을 그대로 창에 넣으면 각각 프리마켓 마지막·애프터 첫 봉이 된다.
    #[test]
    fn ls_raw_g3203_labels_are_interval_end() {
        let raw = raw_bars(G3203_AAPL_20260807_1M);
        let open_bar = find(&raw, "20260807", "093100");
        assert_eq!(open_bar.volume, 56235.0, "개장 물량은 09:31 라벨에 있다");
        assert_eq!(open_bar.session, Some(us_session::REGULAR));
        // 수정 전에는 이 봉(09:29~09:30 내용, 944주)이 정규장 첫 봉이었다.
        let mislabeled = find(&raw, "20260807", "093000");
        assert_eq!(mislabeled.volume, 944.0);
        assert_eq!(mislabeled.session, Some(us_session::REGULAR));
        // 그리고 종가 크로스가 애프터로 넘어가 있었다.
        let cross = find(&raw, "20260807", "160000");
        assert_eq!(cross.volume, 74588.0);
        assert_eq!(cross.session, Some(us_session::AFTER));
    }

    /// 요구 1-a — **정규장 개장 물량이 정규장 첫 봉에 들어간다.**
    /// 1분봉 56,235주와 3분봉 108,233주가 각각 그 세션의 첫 봉이어야 한다.
    #[test]
    fn opening_auction_volume_lands_in_the_first_regular_bar() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let first = first_of(&bars, us_session::REGULAR);
        assert_eq!(first.local_time, "093000");
        assert_eq!(
            first.volume, 56235.0,
            "개장 물량이 정규장 첫 봉에 있어야 한다"
        );
        assert_eq!(first.open, 311.37);
        // 09:29~09:30 내용(944주)은 프리마켓 마지막 봉이다.
        let last_pre = last_of(&bars, us_session::PREMARKET);
        assert_eq!(last_pre.local_time, "092900");
        assert_eq!(last_pre.volume, 944.0);

        let bars3 = relabeled(G3203_AAPL_20260807_3M, 3);
        let first3 = first_of(&bars3, us_session::REGULAR);
        assert_eq!(first3.local_time, "093000");
        assert_eq!(first3.volume, 108233.0);
        // 3분 격자는 정규장 경계(570분)를 나눈다 — 걸치는 봉이 없다.
        assert!(us_session::session_grid_exact(3));
    }

    /// 요구 1-b — **마감 물량이 정규장 마지막 봉에 들어간다.**
    /// 종가 크로스(1분 74,588 / 3분 161,407)가 애프터 첫 봉이 아니라 정규장
    /// 마지막 봉이어야 한다. 이걸 놓치면 정규장 종가가 313.37 이 아니라 313.67 이 된다.
    #[test]
    fn closing_cross_volume_lands_in_the_last_regular_bar() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let last = last_of(&bars, us_session::REGULAR);
        assert_eq!(last.local_time, "155900");
        assert_eq!(
            last.volume, 74588.0,
            "종가 크로스가 정규장 마지막 봉에 있어야 한다"
        );
        assert_eq!(last.close, 313.37, "정규장 종가");
        let first_after = first_of(&bars, us_session::AFTER);
        assert_eq!(first_after.local_time, "160000");
        assert_eq!(first_after.volume, 35699.0);

        let bars3 = relabeled(G3203_AAPL_20260807_3M, 3);
        let last3 = last_of(&bars3, us_session::REGULAR);
        assert_eq!(last3.local_time, "155700");
        assert_eq!(last3.volume, 161407.0);
        assert_eq!(last3.close, 313.37);
        assert_eq!(first_of(&bars3, us_session::AFTER).local_time, "160000");
    }

    /// 요구 1-c — **프리마켓 첫 봉 경계.** 첫 프리마켓 봉의 시작이 정확히 창의
    /// 시작(ET 04:00:00)이어야 한다. 이 경계는 실측상 04:00 정각 봉이 없어 세션
    /// **코드**는 어차피 안 바뀌지만, 라벨이 04:01 이면 그 봉이 덮는 구간을 한 분
    /// 잘못 말하는 것이다(그게 곧 x축 오차다).
    #[test]
    fn premarket_first_bar_starts_exactly_at_the_window_edge() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let first = first_of(&bars, us_session::PREMARKET);
        assert_eq!(first.local_time, "040000");
        assert_eq!(first.volume, 1014.0);
        assert_eq!(
            first.ts,
            us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", "040000")
        );
        // 그 직전 봉은 아직 오버나이트(주간거래)다 — 프리마켓으로 끌려오지 않는다.
        let prev = bars
            .iter()
            .rev()
            .find(|c| c.ts < first.ts)
            .expect("직전 봉");
        assert_eq!(prev.session, Some(us_session::DAYTIME));
        assert_eq!(prev.local_time, "031900");
        // 수정 전에는 이 봉이 04:01 로 라벨돼 있었다.
        assert_eq!(
            find(&raw_bars(G3203_AAPL_20260807_1M), "20260807", "040100").volume,
            1014.0
        );
    }

    /// 요구 1-d — **자정을 걸치는 주간거래가 한 조각으로 이어진다.**
    /// 시간표상 `daytime` 은 `[20:00,24:00)` + `[00:00,04:00)` 두 줄이지만, 같은
    /// 거래일에 묶여야 오버나이트 곡선이 자정에서 끊기지 않는다(CLAUDE.md 13).
    #[test]
    fn overnight_daytime_stays_one_run_across_midnight() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let overnight: Vec<&OverseasCandle> = bars
            .iter()
            .filter(|c| c.trading_date == "2026-08-07" && c.session == Some(us_session::DAYTIME))
            .collect();
        // 20:00 부터 03:19 까지 한 덩어리 — 날짜는 두 개(08-06/08-07)지만 거래일은 하나다.
        assert_eq!(overnight.first().unwrap().local_time, "200000");
        assert_eq!(overnight.first().unwrap().local_date, "20260806");
        assert_eq!(overnight.last().unwrap().local_time, "031900");
        assert_eq!(overnight.last().unwrap().local_date, "20260807");
        assert!(overnight.iter().all(|c| c.trading_date == "2026-08-07"));
        assert!(overnight.windows(2).all(|w| w[0].ts < w[1].ts), "시간순");

        // 자정을 넘는 봉: 원문 라벨 `20260807 000000` 은 실제로 08-06 23:59~00:00
        // 구간이다. 문자열로 1분을 빼면 나올 수 없는 값이라 epoch 로 되돌린다.
        let crossing = find(&bars, "20260806", "235900");
        assert_eq!(crossing.volume, 12.0);
        assert_eq!(crossing.trading_date, "2026-08-07");
        assert_eq!(crossing.session, Some(us_session::DAYTIME));
        assert_eq!(
            crossing.ts + 60,
            us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", "000000")
        );
        // 20:00 봉의 거래일은 익일(금)이다 — 목요일 밤이 금요일 거래일에 속한다.
        assert_eq!(find(&bars, "20260806", "200000").trading_date, "2026-08-07");
    }

    /// 요구 1-e — **DST 전환일 경계.** 라벨을 문자열로 빼면 존재하지 않는 벽시계를
    /// 만들거나 고정 오프셋을 굳히게 된다(CLAUDE.md 12 "KST 고정 오프셋 금지"의
    /// ET 판). epoch 로 되돌리므로 결과는 항상 실재하는 순간이다.
    #[test]
    fn dst_transition_edges_relabel_to_real_wall_clocks() {
        let bars = relabeled(G3203_DST_EDGES_1M, 1);
        let utc = |y, m, d, hh, mi| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .and_then(|nd| nd.and_hms_opt(hh, mi, 0))
                .unwrap()
                .and_utc()
                .timestamp()
        };

        // 봄 갭: 2026-03-08 03:00 EDT 의 1분 전은 02:59 가 **아니라** 01:59 EST 다.
        let gap = &bars[1];
        assert_eq!(
            (gap.local_date.as_str(), gap.local_time.as_str()),
            ("20260308", "015900")
        );
        assert_eq!(gap.ts, utc(2026, 3, 8, 6, 59));

        // 가을 중복: 2026-11-01 02:00 EST 의 1분 전은 01:59 EST(두 번째 통과)다.
        let fall = &bars[3];
        assert_eq!(
            (fall.local_date.as_str(), fall.local_time.as_str()),
            ("20261101", "015900")
        );
        assert_eq!(fall.ts, utc(2026, 11, 1, 6, 59));

        // 같은 벽시계(09:30)가 EST 주와 EDT 주에서 다른 UTC 로 간다.
        let est = &bars[0]; // 2026-03-06 금 (EST, UTC-5)
        let edt = &bars[2]; // 2026-03-09 월 (EDT, UTC-4)
        assert_eq!(est.local_time, "093000");
        assert_eq!(edt.local_time, "093000");
        assert_eq!(est.ts, utc(2026, 3, 6, 14, 30));
        assert_eq!(edt.ts, utc(2026, 3, 9, 13, 30));
        assert_eq!(est.session, Some(us_session::REGULAR));
        assert_eq!(edt.session, Some(us_session::REGULAR));
        // 전환 주말(일요일 새벽)은 거래일이 주말이라 닫혀 있다 — 라벨만 검증했다.
        assert_eq!(gap.session, Some(us_session::CLOSED));
    }

    /// 구조 불변식 — 싸니까 항상 켜 둔다. 판정기가 두 벌이 되면 여기서 잡힌다.
    #[test]
    fn relabeled_bars_hold_the_structural_invariants() {
        for (fixture, ncnt) in [(G3203_AAPL_20260807_1M, 1u32), (G3203_AAPL_20260807_3M, 3)] {
            let bars = relabeled(fixture, ncnt);
            for c in &bars {
                // 세션 라벨은 **시작 순간**의 판정과 일치해야 한다(판정기 이중화 방지).
                assert_eq!(c.session, Some(us_session::at(c.ts).code), "{c:?}");
                assert_eq!(c.trading_date, us_session::at(c.ts).trading_date, "{c:?}");
                // local_date/local_time 이 ts 와 같은 순간을 가리킨다.
                assert_eq!(
                    us_session::local_yyyymmdd_hhmmss_to_epoch(&c.local_date, &c.local_time),
                    c.ts,
                    "{c:?}"
                );
            }
            assert!(
                bars.windows(2).all(|w| w[0].ts < w[1].ts),
                "오름차순·중복 0"
            );
            // 정규장 봉은 전부 [09:30,16:00) 안에서 시작한다.
            for c in bars
                .iter()
                .filter(|c| c.session == Some(us_session::REGULAR))
            {
                assert!(
                    ("093000".."160000").contains(&c.local_time.as_str()),
                    "{c:?}"
                );
            }
            for c in bars.iter().filter(|c| c.session == Some(us_session::AFTER)) {
                assert!(
                    ("160000".."200000").contains(&c.local_time.as_str()),
                    "{c:?}"
                );
            }
        }
    }

    /// 응답까지 통과했을 때도 같은 답이 나오는가 — 분봉 `session=regular` 요청은
    /// D14-c 로 `all`(프리·정규·애프터 시간순)로 정규화되고, 그 안에 개장·마감
    /// 물량이 그대로 있어야 한다(요구 1 의 화면 쪽 확인).
    #[test]
    fn rendered_regular_tab_contains_both_auctions() {
        let mut fetch = OverseasChartFetch {
            tr: "g3203".into(),
            candles: relabeled(G3203_AAPL_20260807_1M, 1),
            market_open_local: "200000".into(),
            market_close_local: "180000".into(),
            ..Default::default()
        };
        fetch.candles.sort_by_key(|c| c.ts);
        let data = Arc::new(super::ChartResult {
            fetch,
            prov: super::Provenance {
                source: "ls_g3203".into(),
                include_today: true,
                ..Default::default()
            },
        });
        let session = normalize_chart_session(Some(1), Some(us_session::REGULAR));
        let out = render("AAPL", "82", "1m", Some(1), session, 3000, &data, false, None);
        assert_eq!(out["session"], "all");
        let rows = out["candles"].as_array().unwrap();
        // 주간거래(20:00~04:00) 봉은 시간순에서 빠지고 04:00 프리마켓부터 시작한다.
        assert_eq!(rows.first().unwrap()["local_time"], "040000");
        // LS 애프터 공급은 e_time(18:00 라벨)에서 끊긴다 — 마지막은 17:59 시작 봉.
        assert_eq!(rows.last().unwrap()["local_time"], "175900");
        assert!(rows.iter().all(|c| c["session"] != "daytime"));
        let row = |time: &str| {
            rows.iter()
                .find(|c| c["local_time"] == time)
                .unwrap_or_else(|| panic!("{time} 봉이 없다"))
        };
        assert_eq!(row("093000")["volume"], 56235.0);
        assert_eq!(row("155900")["volume"], 74588.0);
        assert_eq!(row("155900")["close"], 313.37);
        // 구간 끝(= LS 원문 라벨)도 함께 나가 대조가 가능하다.
        assert_eq!(row("155900")["local_time_end"], "160000");
        assert_eq!(out["bar_labeling"], "interval_start");
        assert_eq!(out["session_exact"], true);
    }

    #[test]
    fn n15_f_daytime_and_premarket_do_not_admit_official_daily_live_leg() {
        // 02:00 ET daytime and 08:00 ET premarket on a weekday.
        for instant in ["2026-09-21T06:00:00Z", "2026-09-21T12:00:00Z"] {
            let ts = chrono::DateTime::parse_from_rfc3339(instant)
                .unwrap()
                .timestamp();
            assert!(!official_daily_live_leg_allowed("D", ts));
        }
    }
