//! 미장(미국 주식) 세션 판정 — 공용 순수 코어는 `us_session_core` 에 0-diff 로 둔다.

use anyhow::{bail, Context, Result};
use chrono::{Datelike, NaiveDate};

#[allow(unused_imports)]
pub use crate::us_session_core::{
    AFTER, BAR_LABELING, BAR_LABELING_NOTE, BROKER_ORDER_WINDOWS, BrokerOrderPolicy,
    BrokerOrderWindow, CLOSED, DAYTIME, DAYTIME_START_LOCAL, OrderDateRollover,
    OrderDateRolloverMode, PREMARKET, REGULAR, SESSION_EXACT_BASIS, SESSION_WINDOW_NOTE,
    UsSessionState, WINDOWS, Window, ZONE_NAME, at, broker_daytime_start_utc,
    broker_order_date_yyyymmdd, broker_order_policy, broker_order_window_at, from_local,
    full_session_settled_date, hyphenate_yyyymmdd, is_daylight_time, label_for,
    local_naive_from_epoch, local_naive_to_epoch, local_yyyymmdd_hhmmss_from_epoch,
    local_yyyymmdd_hhmmss_to_epoch, parse_session_token, session_grid_exact, shift_yyyymmdd,
};
#[allow(unused_imports)]
pub(crate) use crate::us_session_core::{last_weekday_on_or_before, settled_date_at_et_cutoff};

/// ET 현지 오늘 날짜(`YYYYMMDD`). 미장 차트 조회 구간의 기본 상한이다.
pub fn today_local_yyyymmdd() -> String {
    local_naive_from_epoch(chrono::Utc::now().timestamp())
        .format("%Y%m%d")
        .to_string()
}

pub(crate) fn period_start(date: NaiveDate, period: &str) -> Result<NaiveDate> {
    Ok(match period {
        "D" => date,
        "W" => date - chrono::Duration::days(i64::from(date.weekday().num_days_from_monday())),
        "M" => date.with_day(1).context("invalid_period")?,
        "Y" => NaiveDate::from_ymd_opt(date.year(), 1, 1).context("invalid_period")?,
        _ => bail!("unsupported_forming_request"),
    })

}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::us_session_core::{MINUTES_PER_DAY, REGULAR_START_MIN, SESSION_BOUNDARY_MINUTES};
    use chrono::{Duration, Weekday};
    use serde::Deserialize;

    #[test]
    fn daylight_time_boundaries_cover_pre_2007_and_current_rules() {
        let utc = |y, m, d, h| {
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        // 2006: 4/2 07:00 UTC 시작, 10/29 06:00 UTC 종료.
        assert!(!is_daylight_time(utc(2006, 3, 20, 12)));
        assert!(!is_daylight_time(utc(2006, 4, 2, 6)));
        assert!(is_daylight_time(utc(2006, 4, 2, 7)));
        assert!(is_daylight_time(utc(2006, 10, 29, 5)));
        assert!(!is_daylight_time(utc(2006, 10, 29, 6)));
        // 2026: 3/8 07:00 UTC 시작, 11/1 06:00 UTC 종료.
        assert!(!is_daylight_time(utc(2026, 3, 8, 6)));
        assert!(is_daylight_time(utc(2026, 3, 8, 7)));
        assert!(is_daylight_time(utc(2026, 11, 1, 5)));
        assert!(!is_daylight_time(utc(2026, 11, 1, 6)));
    }

    // ---- 계약본 대조 -------------------------------------------------------

    /// Go(`ussession`, `ls-market-feed`)·TS(`us-session.ts`) 구현이 읽는 것과
    /// **같은 파일**이다. 없으면 skip 이 아니라 실패해야 장치로 기능한다.
    const CONTRACT_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contracts/us-session-contract.json"
    );
    const BROKER_CONTRACT_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contracts/us-broker-order-window-contract.json"
    );

    #[derive(Deserialize)]
    struct ContractWindow {
        code: String,
        label: String,
        start_min: i32,
        end_min: i32,
    }

    #[derive(Deserialize)]
    struct ContractCase {
        why: String,
        instant: String,
        et: String,
        code: String,
        trading_date: String,
        open: bool,
    }

    #[derive(Deserialize)]
    struct Contract {
        timezone: String,
        windows: Vec<ContractWindow>,
        cases: Vec<ContractCase>,
    }

    #[derive(Deserialize)]
    struct BrokerContract {
        version: i32,
        timezone: String,
        extends: String,
        broker_order_windows: std::collections::BTreeMap<String, ContractBrokerPolicy>,
        broker_order_cases: Vec<ContractBrokerCase>,
    }

    #[derive(Deserialize)]
    struct ContractRollover {
        mode: String,
        rollover_et_min: Option<i32>,
        effective_from: Option<String>,
        legacy_mode: Option<String>,
        legacy_rollover_et_min: Option<i32>,
    }

    #[derive(Deserialize)]
    struct ContractBrokerPolicy {
        source: String,
        daytime_enabled: bool,
        daytime_start_et_min: Option<i32>,
        daytime_start_kst_min: Option<i32>,
        daytime_end_et_min: Option<i32>,
        premarket_enabled: bool,
        regular_enabled: bool,
        after_enabled: bool,
        after_end_et_min: Option<i32>,
        after_end_kst_min: Option<i32>,
        order_date_rollover: ContractRollover,
    }

    #[derive(Deserialize)]
    struct ContractBrokerCase {
        why: String,
        provider: String,
        instant: String,
        open: bool,
        phase: String,
        order_date: String,
    }

    fn load_contract() -> Contract {
        let raw = std::fs::read_to_string(CONTRACT_PATH).unwrap_or_else(|e| {
            panic!("계약본을 읽지 못했다({CONTRACT_PATH}): {e} — 구현이 조용히 갈라진다")
        });
        serde_json::from_str(&raw).expect("계약본 JSON 파싱 실패")
    }

    fn load_broker_contract() -> BrokerContract {
        let raw = std::fs::read_to_string(BROKER_CONTRACT_PATH).unwrap_or_else(|e| {
            panic!(
                "브로커 주문창 계약본을 읽지 못했다({BROKER_CONTRACT_PATH}): {e} — 구현이 조용히 갈라진다"
            )
        });
        serde_json::from_str(&raw).expect("브로커 주문창 계약본 JSON 파싱 실패")
    }

    /// 시간표가 계약본과 같은가. 상수 하나만 옮겨도 여기서 잡힌다.
    #[test]
    fn windows_match_the_shared_contract() {
        let c = load_contract();
        assert_eq!(c.timezone, ZONE_NAME);
        assert_eq!(WINDOWS.len(), c.windows.len(), "창 개수");
        for (i, want) in c.windows.iter().enumerate() {
            let got = WINDOWS[i];
            assert_eq!(got.code, want.code, "창[{i}] code");
            assert_eq!(got.label, want.label, "창[{i}] label");
            assert_eq!(got.start_min, want.start_min, "창[{i}] start_min");
            assert_eq!(got.end_min, want.end_min, "창[{i}] end_min");
        }
        // 표가 하루를 빈틈·겹침 없이 덮는가.
        assert_eq!(WINDOWS[0].start_min, 0);
        assert_eq!(WINDOWS[WINDOWS.len() - 1].end_min, MINUTES_PER_DAY);
        for i in 1..WINDOWS.len() {
            assert_eq!(
                WINDOWS[i].start_min,
                WINDOWS[i - 1].end_min,
                "창[{i}] 이 앞 창과 붙어 있지 않다"
            );
        }
    }

    /// 계약본의 판정 케이스를 **절대 시각 경로(`at`)** 로 통과시킨다. DST 전환,
    /// 자정 넘김, 한국 월요일 주간거래, 주말 판정이 여기에 다 들어 있다.
    #[test]
    fn absolute_instants_match_the_shared_contract_cases() {
        for case in load_contract().cases {
            let dt = chrono::DateTime::parse_from_rfc3339(&case.instant)
                .unwrap_or_else(|e| panic!("instant 파싱 실패({}): {e}", case.instant));
            let state = at(dt.timestamp());
            let et = format!("{} {}", state.et_date, state.et_time);
            assert_eq!(et, case.et, "[{}] ET 벽시계", case.why);
            assert_eq!(state.code, case.code, "[{}] 세션 코드", case.why);
            assert_eq!(
                state.trading_date, case.trading_date,
                "[{}] 거래일",
                case.why
            );
            assert_eq!(state.open, case.open, "[{}] open", case.why);
        }
    }

    /// **현지 시각 경로(`from_local`)** 도 같은 답을 낸다 — LS 차트/체결은 이쪽을
    /// 쓰므로, 두 경로가 갈리면 봉 라벨과 시계 라벨이 어긋난다.
    #[test]
    fn local_wall_clock_path_agrees_with_the_absolute_path() {
        for case in load_contract().cases {
            let (date, time) = case.et.split_once(' ').expect("et 형식");
            let state =
                from_local(date, time).unwrap_or_else(|| panic!("from_local 실패: {}", case.et));
            assert_eq!(state.code, case.code, "[{}] 세션 코드", case.why);
            assert_eq!(
                state.trading_date, case.trading_date,
                "[{}] 거래일",
                case.why
            );
            assert_eq!(state.open, case.open, "[{}] open", case.why);
        }
    }

    // ---- 브로커 주문창 계약 ------------------------------------------------

    /// 브로커 주문창 표가 계약본과 **전 필드** 1:1 인가.
    #[test]
    fn broker_order_windows_match_the_shared_contract() {
        let c = load_broker_contract();
        assert_eq!(c.version, 1);
        assert_eq!(c.timezone, ZONE_NAME);
        assert_eq!(c.extends, "us-session-contract.json");
        assert_eq!(BROKER_ORDER_WINDOWS.len(), c.broker_order_windows.len());
        for (provider, want) in &c.broker_order_windows {
            let got = broker_order_policy(provider)
                .unwrap_or_else(|| panic!("{provider}: Rust 표에 없다"));
            assert_eq!(got.source, want.source, "{provider} source");
            assert_eq!(got.daytime_enabled, want.daytime_enabled, "{provider} daytime");
            assert_eq!(got.daytime_start_et_min, want.daytime_start_et_min, "{provider} start et");
            assert_eq!(got.daytime_start_kst_min, want.daytime_start_kst_min, "{provider} start kst");
            assert_eq!(got.daytime_end_et_min, want.daytime_end_et_min, "{provider} end et");
            assert_eq!(got.premarket_enabled, want.premarket_enabled, "{provider} premarket");
            assert_eq!(got.regular_enabled, want.regular_enabled, "{provider} regular");
            assert_eq!(got.after_enabled, want.after_enabled, "{provider} after");
            assert_eq!(got.after_end_et_min, want.after_end_et_min, "{provider} after end et");
            assert_eq!(got.after_end_kst_min, want.after_end_kst_min, "{provider} after end kst");
            let mode = match got.order_date_rollover.mode {
                OrderDateRolloverMode::EtMinute => "et_minute",
                OrderDateRolloverMode::EtDate => "et_date",
            };
            assert_eq!(mode, want.order_date_rollover.mode, "{provider} rollover mode");
            assert_eq!(
                got.order_date_rollover.rollover_et_min, want.order_date_rollover.rollover_et_min,
                "{provider} rollover minute"
            );
            assert_eq!(
                got.order_date_rollover.effective_from,
                want.order_date_rollover.effective_from.as_deref(),
                "{provider} rollover effective_from"
            );
            let legacy_mode = got.order_date_rollover.legacy_mode.map(|mode| match mode {
                OrderDateRolloverMode::EtMinute => "et_minute",
                OrderDateRolloverMode::EtDate => "et_date",
            });
            assert_eq!(
                legacy_mode,
                want.order_date_rollover.legacy_mode.as_deref(),
                "{provider} rollover legacy_mode"
            );
            assert_eq!(
                got.order_date_rollover.legacy_rollover_et_min,
                want.order_date_rollover.legacy_rollover_et_min,
                "{provider} rollover legacy minute"
            );
        }
        assert!(broker_order_policy("unknown").is_none(), "미등록 브로커는 fail-closed");
    }

    /// 계약본의 브로커 주문 경계 케이스를 고정 시각으로 전수 검증한다.
    #[test]
    fn broker_order_cases_match_the_shared_contract() {
        let c = load_broker_contract();
        assert!(!c.broker_order_cases.is_empty());
        for case in c.broker_order_cases {
            let dt = chrono::DateTime::parse_from_rfc3339(&case.instant)
                .unwrap_or_else(|e| panic!("instant 파싱 실패({}): {e}", case.instant));
            let got = broker_order_window_at(&case.provider, dt.timestamp());
            assert_eq!(got.open, case.open, "[{}] open", case.why);
            assert_eq!(got.phase, case.phase, "[{}] phase", case.why);
            assert_eq!(got.order_date, case.order_date, "[{}] order_date", case.why);
            let compact = case.order_date.replace('-', "");
            assert_eq!(
                broker_order_date_yyyymmdd(&case.provider, dt.timestamp()).as_deref(),
                Some(compact.as_str()),
                "[{}] yyyymmdd",
                case.why
            );
        }
    }

    // ---- 이 모듈 고유(차트 경로) 규약 --------------------------------------

    use crate::test_support::time::et_naive as et;

    /// EDT(여름)와 EST(겨울)에서 같은 벽시계가 다른 epoch 로 간다 — 고정 오프셋을
    /// 쓰면 이 테스트가 깨진다(CLAUDE.md 12).
    #[test]
    fn local_wall_clock_uses_the_right_eastern_offset() {
        assert_eq!(
            local_naive_to_epoch(et(2026, 8, 7, 9, 30, 0)),
            et(2026, 8, 7, 13, 30, 0).and_utc().timestamp(),
            "EDT 는 UTC-4"
        );
        assert_eq!(
            local_naive_to_epoch(et(2026, 1, 15, 9, 30, 0)),
            et(2026, 1, 15, 14, 30, 0).and_utc().timestamp(),
            "EST 는 UTC-5"
        );
        // KST 고정 오프셋(+9)으로 해석하면 나오는 값과 반드시 달라야 한다.
        assert_ne!(
            local_naive_to_epoch(et(2026, 8, 7, 9, 30, 0)),
            crate::candle_time::kst_naive_to_epoch(et(2026, 8, 7, 9, 30, 0))
        );
    }

    /// 가을 중복 시각은 먼저 오는 EDT 로, 봄 갭은 EDT 로 정규화한다(0 을 뱉지 않는다).
    #[test]
    fn dst_edges_resolve_deterministically() {
        assert_eq!(
            local_naive_to_epoch(et(2026, 11, 1, 1, 30, 0)),
            et(2026, 11, 1, 5, 30, 0).and_utc().timestamp()
        );
        let gap = local_naive_to_epoch(et(2026, 3, 8, 2, 30, 0));
        assert_eq!(gap, et(2026, 3, 8, 6, 30, 0).and_utc().timestamp());
        assert_ne!(gap, 0);
    }

    /// 분봉은 현지 벽시계 → 절대 epoch, 일봉(시각 없음)은 그 날짜의 UTC 자정.
    #[test]
    fn date_time_pairs_convert_by_series_convention() {
        assert_eq!(
            local_yyyymmdd_hhmmss_to_epoch("20260807", "093000"),
            et(2026, 8, 7, 13, 30, 0).and_utc().timestamp()
        );
        assert_eq!(
            local_yyyymmdd_hhmmss_to_epoch("20260807", ""),
            et(2026, 8, 7, 0, 0, 0).and_utc().timestamp()
        );
        assert_eq!(local_yyyymmdd_hhmmss_to_epoch("2026087", "093000"), 0);
        assert_eq!(local_yyyymmdd_hhmmss_to_epoch("", ""), 0);
    }

    /// epoch → 현지 벽시계 문자열이 LS 원문 형식으로 되돌아온다(왕복 무손실).
    /// 봉 라벨을 끝→시작으로 되돌릴 때 쓰는 방향이라 여기가 어긋나면 모든 봉의
    /// `local_time` 이 어긋난다.
    #[test]
    fn epoch_round_trips_to_the_ls_local_wall_clock_format() {
        for (d, t) in [
            ("20260807", "093000"),
            ("20260807", "000000"),
            ("20260806", "235900"),
            ("20260115", "093000"), // EST
            ("20260309", "040000"), // 봄 전환 다음날(EDT)
        ] {
            let ts = local_yyyymmdd_hhmmss_to_epoch(d, t);
            assert_eq!(local_yyyymmdd_hhmmss_from_epoch(ts), (d.into(), t.into()));
        }
        // 자정 직후에서 한 분 되돌리면 전날 23:59 다 — 문자열 뺄셈으로는 나올 수
        // 없는 값이고, 오버나이트 봉이 자정에서 끊기지 않으려면 이게 맞아야 한다.
        let midnight = local_yyyymmdd_hhmmss_to_epoch("20260807", "000000");
        assert_eq!(
            local_yyyymmdd_hhmmss_from_epoch(midnight - 60),
            ("20260806".into(), "235900".into())
        );
    }

    /// 봄 갭(존재하지 않는 벽시계)을 결과로 만들지 않는다. 2026-03-08 03:00 EDT 의
    /// 1분 전은 02:59 가 아니라 **01:59 EST** 다 — 라벨을 문자열로 빼면 여기서
    /// 없는 시각(02:59)을 만들어 낸다.
    #[test]
    fn stepping_back_across_the_spring_gap_lands_on_a_real_wall_clock() {
        let ts = local_yyyymmdd_hhmmss_to_epoch("20260308", "030000");
        assert_eq!(
            local_yyyymmdd_hhmmss_from_epoch(ts - 60),
            ("20260308".into(), "015900".into())
        );
    }

    /// 격자 정합 판정 — 세션 경계(240/570/960/1200)를 나누는 주기만 참이다.
    #[test]
    fn grid_alignment_decides_whether_buckets_split_session_edges() {
        for n in [1, 2, 3, 5, 6, 10, 15, 30] {
            assert!(session_grid_exact(n), "{n}분은 경계를 나눈다");
        }
        // 60분(1시간)이 여기 들어간다 — 자정 정렬 1시간 격자는 09:00~10:00 봉 안에
        // 개장을 담아 프리마켓과 정규장을 한 봉에 섞는다.
        for n in [0, 4, 7, 9, 45, 60, 240] {
            assert!(!session_grid_exact(n), "{n}분은 경계를 걸친다");
        }
        // 걸림돌은 항상 570(09:30)이다.
        assert_eq!(REGULAR_START_MIN % 4, 2);
        assert_eq!(REGULAR_START_MIN % 45, 30);
        assert_eq!(REGULAR_START_MIN % 60, 30);
        // 4분·60분은 나머지 세 경계(240/960/1200)를 전부 나누는데도 거짓이다 —
        // 오직 09:30 때문이다. 30분 단위가 아닌 개장 시각이 유일한 걸림돌임을 못박는다.
        for n in [4u32, 60] {
            assert_eq!(
                SESSION_BOUNDARY_MINUTES
                    .iter()
                    .filter(|m| *m % (n as i32) != 0)
                    .collect::<Vec<_>>(),
                vec![&REGULAR_START_MIN],
                "{n}분에서 어긋나는 경계는 정규장 개장뿐이어야 한다"
            );
        }
    }

    /// 주간거래 시작 상수가 LS 헤더(`s_time`)와 같은 값이다. 실측 2026-08-07
    /// AAPL/NAS 응답의 `s_time` 이 `"200000"` 이었다 — 표를 옮기면 여기서 잡힌다.
    #[test]
    fn daytime_start_matches_the_ls_header_value() {
        assert_eq!(DAYTIME_START_LOCAL, "200000");
        let (_, t) = local_yyyymmdd_hhmmss_from_epoch(local_yyyymmdd_hhmmss_to_epoch(
            "20260806",
            DAYTIME_START_LOCAL,
        ));
        assert_eq!(t, "200000");
        assert_eq!(
            from_local("20260806", DAYTIME_START_LOCAL).map(|s| s.code),
            Some(DAYTIME)
        );
        // 그 1분 전은 아직 애프터다(반열림 경계).
        assert_eq!(
            from_local("20260806", "195900").map(|s| s.code),
            Some(AFTER)
        );
    }

    /// 깨진 현지 시각은 세션을 만들지 않는다 — 추측으로 라벨을 붙이면 그게 혼입이다.
    #[test]
    fn malformed_local_values_have_no_session() {
        for (d, t) in [
            ("", "093000"),
            ("20260807", "9:3"),
            ("20260807", "246000"),
            ("2026-08-07", "abcdef"),
            ("bad", "093000"),
        ] {
            assert!(from_local(d, t).is_none(), "{d} {t}");
        }
        // 정상값은 통과하고 구분자 표기도 받아 준다.
        assert_eq!(
            from_local("2026-08-07", "09:30:00").map(|s| s.code),
            Some(REGULAR)
        );
        assert_eq!(
            from_local("20260807", "0930").map(|s| s.code),
            Some(REGULAR)
        );
    }

    /// 탭 id 별칭 해석은 게이트웨이 `ussession.Parse` 와 같은 표여야 한다.
    #[test]
    fn session_tokens_accept_desk_tab_ids_and_bus_codes() {
        assert_eq!(parse_session_token(Some("pre")), Some(PREMARKET));
        assert_eq!(parse_session_token(Some("PREMARKET")), Some(PREMARKET));
        assert_eq!(parse_session_token(Some(" regular ")), Some(REGULAR));
        assert_eq!(parse_session_token(Some("after-market")), Some(AFTER));
        assert_eq!(parse_session_token(Some("overnight")), Some(DAYTIME));
        assert_eq!(parse_session_token(Some("closed")), Some(CLOSED));
        assert_eq!(parse_session_token(Some("all")), None);
        assert_eq!(parse_session_token(Some("")), None);
        assert_eq!(parse_session_token(None), None);
    }

    #[test]
    fn shift_yyyymmdd_crosses_month_and_year_boundaries() {
        assert_eq!(shift_yyyymmdd("20260301", -1), "20260228");
        assert_eq!(shift_yyyymmdd("20260101", -1), "20251231");
        assert_eq!(shift_yyyymmdd("20260807", 0), "20260807");
        assert_eq!(shift_yyyymmdd("bad", -1), "bad");
    }

    /// 11월 첫째 일요일(가을 DST 종료일).
    fn first_sunday_of_november(year: i32) -> NaiveDate {
        let mut d = NaiveDate::from_ymd_opt(year, 11, 1).unwrap();
        while d.weekday() != Weekday::Sun {
            d += Duration::days(1);
        }
        d
    }

    /// 3월 둘째 일요일(봄 DST 시작일).
    fn second_sunday_of_march(year: i32) -> NaiveDate {
        let mut d = NaiveDate::from_ymd_opt(year, 3, 1).unwrap();
        while d.weekday() != Weekday::Sun {
            d += Duration::days(1);
        }
        d + Duration::days(7)
    }

    /// 벽시계 + 고정 UTC 오프셋(초, 서쪽이면 양수 4h/5h) → epoch. 모호 시각의
    /// 어느 통과인지 호출자가 직접 지정한다.
    fn wall_epoch(date: NaiveDate, h: u32, m: u32, offset_secs: i64) -> i64 {
        date.and_hms_opt(h, m, 0).unwrap().and_utc().timestamp() + offset_secs
    }

    /// 가을 DST 종료 일요일 01:xx ET 는 EDT 첫 통과·EST 두 번째 통과 모두, 그리고 일요일
    /// 20:00 ET 개시 전까지 전부 `closed` 다(15 U.S.C. § 260a + 주간거래 시간표).
    #[test]
    fn fall_dst_sunday_ambiguous_hour_is_always_closed_in_both_passes() {
        let (edt, est) = (4 * 3600, 5 * 3600);
        for year in 2024..=2027 {
            let sun = first_sunday_of_november(year);
            let fri = sun - Duration::days(2);
            let mon = sun + Duration::days(1);
            let ymd = |d: NaiveDate| d.format("%Y-%m-%d").to_string();

            let s = at(wall_epoch(fri, 19, 59, edt));
            assert_eq!((s.code, s.open, s.trading_date), (AFTER, true, ymd(fri)));
            let s = at(wall_epoch(fri, 20, 0, edt));
            assert_eq!(
                (s.code, s.open, s.trading_date),
                (CLOSED, false, ymd(sun - Duration::days(1)))
            );

            // (시, 분, 오프셋): 00:00..01:59 EDT 첫 통과, 01:00..19:59 EST.
            let mut walls = Vec::new();
            for min in 0..120u32 {
                walls.push((min / 60, min % 60, edt));
            }
            for min in 60..(20 * 60u32) {
                walls.push((min / 60, min % 60, est));
            }
            for (h, m, off) in walls {
                let ts = wall_epoch(sun, h, m, off);
                let want = (CLOSED, false, ymd(sun));
                let a = at(ts);
                assert_eq!(
                    (a.code, a.open, a.trading_date.clone()),
                    want,
                    "at {year} {h:02}:{m:02} off={off}"
                );
                let l = from_local(&sun.format("%Y%m%d").to_string(), &format!("{h:02}{m:02}00"))
                    .unwrap();
                assert_eq!(
                    (l.code, l.open, l.trading_date),
                    want,
                    "from_local {year} {h:02}:{m:02}"
                );
            }

            let s = at(wall_epoch(sun, 20, 0, est));
            assert_eq!((s.code, s.open, s.trading_date), (DAYTIME, true, ymd(mon)));
            for (h, m, code) in [(0, 0, DAYTIME), (3, 59, DAYTIME), (4, 0, PREMARKET)] {
                let s = at(wall_epoch(mon, h, m, est));
                assert_eq!((s.code, s.trading_date), (code, ymd(mon)), "{year} mon {h}:{m}");
            }
        }
    }

    /// 봄·가을 전환 주간의 모든 개장 분은 현지 벽시계로 갔다 와도 같은 epoch·같은 판정이다.
    #[test]
    fn every_open_session_minute_across_dst_weeks_round_trips_bijectively() {
        let (edt, est) = (4 * 3600, 5 * 3600);
        for year in 2024..=2027 {
            let spring = second_sunday_of_march(year);
            let fall = first_sunday_of_november(year);
            for (sun, from_off, to_off) in [(spring, est, edt), (fall, edt, est)] {
                let start = wall_epoch(sun - Duration::days(2), 0, 0, from_off);
                let end = wall_epoch(sun + Duration::days(2), 4, 0, to_off);
                let mut open_minutes = 0;
                let mut ts = start;
                while ts <= end {
                    let state = at(ts);
                    if state.open {
                        open_minutes += 1;
                        let (d, t) = local_yyyymmdd_hhmmss_from_epoch(ts);
                        assert_eq!(local_yyyymmdd_hhmmss_to_epoch(&d, &t), ts, "{d} {t}");
                        assert_eq!(from_local(&d, &t), Some(state), "{d} {t}");
                    }
                    ts += 60;
                }
                assert!(open_minutes > 0, "{year} {sun}");
            }
        }
    }

#[test]
fn period_start_boundaries() {
    for (date, p, want) in [
        ("2026-01-01", "Y", "2026-01-01"),
        ("2026-10-01", "M", "2026-10-01"),
        ("2026-01-02", "W", "2025-12-29"),
    ] {
        assert_eq!(
            period_start(NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(), p)
                .unwrap()
                .to_string(),
            want
        );
    }
}
}

