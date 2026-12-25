//! 미장(미국 주식) 세션 판정 — **계약본에 묶인 4번째 구현**.
//!
//! # 정본은 이 파일이 아니라 계약본이다
//! `apps/open-trading-api/contracts/us-session-contract.json` 이 세션 코드·라벨·
//! 경계·판정 기대값의 정본이다. 이미 세 구현이 그 파일에 묶여 있다:
//!
//! - Go : `api-gateway-go/ussession/` (+ `contract_test.go`)
//! - Go : `ls-market-feed/sessions_us.go` (+ `sessions_us_contract_test.go`)
//! - TS : `strategy_builder/.../desk/us-session.ts` (+ `us-session.test.ts`)
//!
//! 이 모듈은 코어엔진(LS 해외 차트 경로)이 같은 판정을 쓰기 위한 네 번째 구현이고,
//! 아래 `contract` 테스트가 **같은 JSON 파일**을 읽어 표와 판정이 갈라지지 않게
//! 강제한다(파일이 없으면 skip 이 아니라 실패 — skip 하면 장치가 아니다).
//! 시간표를 바꿔야 하면 계약본을 먼저 고치고 네 구현을 함께 고친다
//! (CLAUDE.md 12 "시간표는 한 곳에만 정의한다").
//!
//! # 왜 타임존 변환이 거의 필요 없나
//! LS 해외 TR 은 **현지 시각을 그대로 실어 준다**:
//!
//! - `g3203`/`g3202` 차트: `date` + `loctime`(현지시간) — DOC:22233-22302
//! - `GSC` 실시간 체결: `ovsdate`/`trdtm`(현지) + `kordate`/`kortm`(한국)
//!
//! 그래서 세션 판정은 [`from_local`] 로 끝나고 서머타임 분기가 0줄이다. 변환이
//! 필요한 지점은 차트 봉의 절대 epoch(`ts`)를 만들 때 하나뿐이며, 그 하나를
//! [`local_naive_to_epoch`] 에 가뒀다. 응답에는 `ts` 와 현지 벽시계 원문을 **함께**
//! 실어 프론트가 다시 타임존 계산을 하지 않게 한다.
//!
//! # 겹치는 구간의 거래소 귀속은 따지지 않는다
//! LS 해외 실시간·차트는 주간거래/프리/정규/애프터를 **같은 채널·같은
//! `exchcd`(81/82)** 로 싣고 세션 필드를 주지 않는다(KIS 의 BAQ/BAY/BAA 같은
//! 주간거래 전용 거래소 코드가 LS 에는 없다). 그래서 세션 창(시간)으로만 자르고
//! 겹치는 구간의 거래소 귀속은 판정하지 않는다 — 국장 09:00~15:20 이 KRX·NXT
//! 동시 개장이라 시각으로 구분 불가한 것과 같은 규약이며, 그 사실을
//! [`SESSION_WINDOW_NOTE`] 로 응답에 실어 화면이 그대로 고지하게 한다.
//!
//! # 봉 라벨은 **구간 시작**이다 — 세션 판정도 그 시작 순간으로 한다
//! 세션 창이 반열림 `[start, end)` ([`code_for_minute`])이므로, 봉을 창에 넣을 때
//! 넣는 값은 **그 봉이 덮는 구간의 시작 순간**이어야 한다. 끝 시각을 넣으면 경계
//! 마다 정확히 한 봉씩 앞 세션으로 밀린다.
//!
//! 이게 실제 버그였다(실측 2026-08-07 AAPL, `exchcd=82`). LS `g3203` 은 봉을
//! **끝 시각으로 라벨**해 주는데 그 라벨을 그대로 창에 넣고 있었다:
//!
//! ```text
//! LS 라벨   거래량     넣던 세션   실제 내용            올바른 세션
//! 09:30      944      regular    09:29~09:30          premarket
//! 09:31   56,235      regular    09:30~09:31(개장)     regular  ← 정규장 첫 봉
//! 16:00   74,588      after      15:59~16:00(종가)     regular  ← 정규장 마지막 봉
//! 16:01   35,699      after      16:00~16:01          after
//! ```
//!
//! 그날 종가 크로스(74,588주)가 통째로 애프터로 넘어가 정규장 종가가 313.37 이
//! 아니라 313.67 로 나왔다. 봉 **개수**는 양쪽 다 같아서(390) 카운트만 봐서는
//! 드러나지 않는다.
//!
//! 그래서 이 저장소의 미장 봉은 전부 [`BAR_LABELING`] = `interval_start` 규약으로
//! 통일한다. 국장(피드 `candles.go minuteTsKST` 분 floor, 게이트웨이
//! `market_minute_candles.go` epoch floor, KIS 차트)이 이미 시작 라벨이고,
//! 프론트 `desk/live/chart-bar.ts planLiveBar` 도 시작 라벨을 전제로 "진행 중인 봉"을
//! 고른다. LS 해외 차트만 끝 라벨이면 같은 화면 안에서 x축 의미가 시장마다 갈린다.
//! 변환 지점은 [`crate::ls_overseas_chart::relabel_minute_bars_to_interval_start`]
//! **한 곳**이다.

use anyhow::{bail, Context, Result};

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Weekday};

/// 판정에 쓰는 유일한 타임존. 계약본 `timezone` 과 같아야 한다.
pub const ZONE_NAME: &str = "America/New_York";

/// 세션 창이 시간으로만 잘렸다는 고지 문구(화면 그대로 노출용).
pub const SESSION_WINDOW_NOTE: &str =
    "세션은 현지(ET) 시각 창으로만 자른다. LS 는 주간거래/프리/정규/애프터를 같은 \
     채널·같은 exchcd(81/82)로 싣고 세션 필드를 주지 않으므로, 겹치는 구간의 \
     거래소 귀속은 판정하지 않는다. 봉은 구간 시작 시각으로 라벨하고 그 시작 \
     순간으로 세션을 판정한다(반열림 [시작,끝) 창). 주간거래 봉은 ET 20:00부터다\
     (LS g3203 s_time=200000 이 확인해 준다) — KIS 주간거래 주문 접수는 \
     KST 10:00(≈ET 21:00 EDT)부터라 앞 한 시간은 조회만 되고 주문은 안 된다.";

/// 봉 라벨 규약 — 이 경로가 내보내는 분봉의 `ts`/`local_time` 이 가리키는 지점.
///
/// `interval_start` = 봉이 덮는 구간의 **시작**. `ts_end - ts == 주기` 이고
/// 구간은 `[ts, ts_end)` 반열림이다. 이 값을 응답 최상위에 실어 다음 사람이
/// "이 라벨이 시작이냐 끝이냐"를 다시 추측하지 않게 한다(그 추측이 이번 버그의
/// 원인이었다 — 모듈 문서 참조).
pub const BAR_LABELING: &str = "interval_start";

/// [`BAR_LABELING`] 을 화면이 그대로 고지할 수 있는 한 문장.
pub const BAR_LABELING_NOTE: &str =
    "봉의 ts/local_time 은 구간 **시작** 시각이다(구간은 [ts, ts_end) 반열림). \
     LS g3203 원문은 끝 시각 라벨이라 서버가 한 주기만큼 되돌려 실어 준다 — \
     원문 끝 라벨은 local_time_end/ts_end 로 함께 나간다. 국장 피드·게이트웨이 \
     집계·KIS 차트가 모두 시작 라벨이라 규약을 하나로 맞춘 것이다.";

// 세션 코드 — 계약본 `windows[].code` 및 게이트웨이 `ussession.Code` 와 같은 값.
/// 어느 세션 창에도 들지 않거나, 그 **거래일**이 주말인 구간.
pub const CLOSED: &str = "closed";
/// 한국 주간거래(= 미국 야간/오버나이트). ET 20:00 ~ 익일 04:00.
///
/// **이 창 하나가 오버나이트 세션 전체다.** 앞 한 시간(ET 20:00~21:00)을 따로
/// 떼지 않는 이유:
/// - LS 가 스스로 20:00 이라고 말한다 — `g3203OutBlock.s_time = "200000"`
///   (실측 2026-08-07 AAPL/NAS). 계약본 `daytime` 시작(1200분)과 정확히 같다.
/// - 그 구간에 실제 체결이 있다(실측 2026-08-06 ET 20:01 v=114, 20:03 v=71).
///   잘라내면 실제 체결을 지우는 것이다.
/// - KIS 주간거래(BAQ/BAY/BAA)가 KST 10:00(≈ET 21:00 EDT / 22:00 EST)부터인 것은
///   **브로커 주문 접수 창**이지 시장 경계가 아니다. 실측 2026-08-06~07 AAPL:
///   LS ET 20:03~03:21 / KIS BAQ ET 21:00~03:54 로 LS 가 한 시간 넓다. 그 차이를
///   세션 표에 넣으면 KIS 의 서비스 창을 시장 규약으로 승격시키는 셈이라,
///   주문 창은 별도 정책 축(프론트 `us-session.ts usOrderWindowAt`)에 남긴다.
pub const DAYTIME: &str = "daytime";
/// ET 04:00 ~ 09:30.
pub const PREMARKET: &str = "premarket";
/// ET 09:30 ~ 16:00.
pub const REGULAR: &str = "regular";
/// ET 16:00 ~ 20:00.
pub const AFTER: &str = "after";

// ET 자정 기준 분. **경계는 여기 한 곳에서만 상수화한다.**
const PREMARKET_START_MIN: i32 = 4 * 60; // 04:00
const REGULAR_START_MIN: i32 = 9 * 60 + 30; // 09:30
const AFTER_START_MIN: i32 = 16 * 60; // 16:00
const DAYTIME_START_MIN: i32 = 20 * 60; // 20:00
const MINUTES_PER_DAY: i32 = 24 * 60;

/// 시간표 한 줄. `start_min` 이상 `end_min` 미만(반열림)이다.
/// 주간거래는 자정을 넘으므로 `[00:00,04:00)` 과 `[20:00,24:00)` 두 줄로 쪼개져
/// 있고, 같은 세션임은 `trading_date` 가 묶는다.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Window {
    pub code: &'static str,
    pub label: &'static str,
    pub start_min: i32,
    pub end_min: i32,
}

/// 미장 세션 시간표 — 계약본 `windows` 와 **순서·값·라벨까지** 같아야 한다.
pub const WINDOWS: [Window; 5] = [
    Window {
        code: DAYTIME,
        label: "주간거래",
        start_min: 0,
        end_min: PREMARKET_START_MIN,
    },
    Window {
        code: PREMARKET,
        label: "프리마켓",
        start_min: PREMARKET_START_MIN,
        end_min: REGULAR_START_MIN,
    },
    Window {
        code: REGULAR,
        label: "정규장",
        start_min: REGULAR_START_MIN,
        end_min: AFTER_START_MIN,
    },
    Window {
        code: AFTER,
        label: "애프터마켓",
        start_min: AFTER_START_MIN,
        end_min: DAYTIME_START_MIN,
    },
    Window {
        code: DAYTIME,
        label: "주간거래",
        start_min: DAYTIME_START_MIN,
        end_min: MINUTES_PER_DAY,
    },
];

/// 하루 안의 세션 경계 분(자정·24:00 제외). 격자 정합 판정에만 쓴다.
const SESSION_BOUNDARY_MINUTES: [i32; 4] = [
    PREMARKET_START_MIN,
    REGULAR_START_MIN,
    AFTER_START_MIN,
    DAYTIME_START_MIN,
];

/// 주간거래 시작을 LS 원문 형식(`HHMMSS`)으로. `g3203OutBlock.s_time` 과 대조해
/// "우리 표가 LS 헤더와 같은 값인가"를 응답이 스스로 말하게 하는 데 쓴다.
pub const DAYTIME_START_LOCAL: &str = "200000";

/// N분 봉 격자가 세션 경계를 **정확히** 나누는가.
///
/// 봉이 `[start, start+ncnt분)` 을 덮으므로, 세션 경계가 격자선 위에 있으면 어떤
/// 봉도 두 세션에 걸치지 않는다. ET 자정을 기준점으로 잡은 격자라 판정은
/// "경계 분이 `ncnt` 의 배수인가"로 끝난다.
///
/// 걸림돌은 항상 정규장 개장 `570`분(09:30)이다 — 하루를 나누는 30·60분 격자도
/// 570 을 나누지 못하면 걸린다. **60분봉은 거짓이다**(570 % 60 = 30): 자정 정렬
/// 1시간 격자는 09:00~10:00 봉 안에 개장을 담는다. 참: 1·2·3·5·6·10·15·30.
/// 거짓: 4·7·9·45·60·240.
///
/// **전제(미확정)**: LS 의 N분 격자가 ET 자정에 정렬돼 있다는 것. 실측 근거는
/// 2026-08-07 `ncnt=3` 한 건뿐이다 — 라벨이 09:30/09:33(= 570/573, 둘 다 3의 배수)
/// 로 나왔다. 그래서 응답에는 이 값과 함께 판정 근거 문자열을 실어 추측임을
/// 남긴다([`SESSION_EXACT_BASIS`]).
pub fn session_grid_exact(ncnt: u32) -> bool {
    if ncnt == 0 {
        return false;
    }
    SESSION_BOUNDARY_MINUTES
        .iter()
        .all(|m| m % (ncnt as i32) == 0)
}

/// [`session_grid_exact`] 가 무엇을 근거로 참/거짓을 말했는지(응답 동봉용).
pub const SESSION_EXACT_BASIS: &str = "grid_alignment(assumed_midnight_anchor)";

/// 한 순간의 미장 세션 판정 결과.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsSessionState {
    /// 세션 코드. 거래일이 주말이면 [`CLOSED`].
    pub code: &'static str,
    /// 화면용 한글 라벨.
    pub label: &'static str,
    /// `code != CLOSED` 와 같다(가독성용).
    pub open: bool,
    /// 판정에 실제로 쓴 현지 날짜(YYYY-MM-DD).
    pub et_date: String,
    /// 판정에 실제로 쓴 현지 시각(HH:MM:SS).
    pub et_time: String,
    /// 이 순간이 속한 **거래일**(YYYY-MM-DD). 야간(20:00~)은 익일 거래일이다 —
    /// ET 월요일 21:00 과 화요일 01:00 은 같은 주간거래 세션이므로 같은 거래일이어야
    /// 시계열이 자정에서 두 조각 나지 않는다.
    pub trading_date: String,
}

/// 세션 코드 → 한글 라벨. 미상은 "장 마감".
pub fn label_for(code: &str) -> &'static str {
    for w in WINDOWS {
        if w.code == code {
            return w.label;
        }
    }
    "장 마감"
}

/// UI 탭 id / 쿼리 토큰 → 세션 코드. 데스크 탭 id(`pre`)와 버스 코드(`premarket`)를
/// 모두 받는다(게이트웨이 `ussession.Parse` 와 같은 표). 빈 값·미상은 `None` —
/// 호출부는 그것을 "세션 미지정(전체)"으로 다뤄 기존 동작을 유지해야 한다.
pub fn parse_session_token(token: Option<&str>) -> Option<&'static str> {
    match token?.trim().to_ascii_lowercase().as_str() {
        "daytime" | "day" | "daymarket" | "overnight" => Some(DAYTIME),
        "premarket" | "pre" | "pre-market" => Some(PREMARKET),
        "regular" | "reg" | "main" | "core" => Some(REGULAR),
        "after" | "aftermarket" | "after-market" | "post" => Some(AFTER),
        "closed" => Some(CLOSED),
        _ => None,
    }
}

/// 자정 기준 분 → 세션 코드(주말 판정 전).
fn code_for_minute(minute_of_day: i32) -> &'static str {
    if !(0..MINUTES_PER_DAY).contains(&minute_of_day) {
        return CLOSED;
    }
    for w in WINDOWS {
        if minute_of_day >= w.start_min && minute_of_day < w.end_min {
            return w.code;
        }
    }
    CLOSED
}

/// # 가을 서머타임 종료 일요일(01:xx ET 모호 시각)
///
/// 미 법정 규칙(Energy Policy Act of 2005, 15 U.S.C. § 260a)상 가을 종료는 11월 첫
/// 일요일 `02:00 EDT → 01:00 EST` 이고 봄 시작은 3월 둘째 일요일 `02:00 EST → 03:00
/// EDT` 다. 즉 두 번 오는 `01:00~01:59 ET` 와 없는 `02:00~02:59 ET` 는 **항상 일요일
/// 새벽**이다. 야간 ATS(Blue Ocean·MOON·Bruce)와 LS 주간거래의 시간표는 일요일 20:00
/// ET ~ 금요일 04:00 ET(일~목 `20:00~04:00 ET` 야간 세션) 이므로 금요일 20:00 ET 마감부터
/// 일요일 20:00 ET 개시 전까지는 주말 휴장이다. 따라서 가을 일요일 `01:xx` 는 EDT 첫
/// 통과든 EST 두 번째 통과든 개장 세션이 **0회**이며, 아래 거래일 기준 주말 판정으로
/// 둘 다 `closed`(거래일 = 그 일요일)가 된다. 모든 개장 세션 시각이 모호 구간과 겹치지
/// 않으므로 [`local_naive_to_epoch`] 는 개장 봉에 대해 무손실 1:1 왕복이다
/// (`every_open_session_minute_across_dst_weeks_round_trips_bijectively`).
fn from_parts(date: NaiveDate, minute_of_day: i32, et_time: String) -> UsSessionState {
    // 야간 주간거래는 익일 거래일에 속한다.
    let trading_day = if minute_of_day >= DAYTIME_START_MIN {
        date + Duration::days(1)
    } else {
        date
    };
    let mut code = code_for_minute(minute_of_day);
    // 주말 판정은 **거래일** 기준이다. ET 일요일 21:00 은 거래일이 월요일이므로
    // 열려 있고(= 한국 월요일 오전 주간거래), ET 금요일 21:00 은 거래일이
    // 토요일이라 닫혀 있다. "요일은 ET, 시각은 KST" 로 기준이 섞여 있던 종전
    // 게이트웨이 구현은 ET 일요일을 통째로 막아 한국 월요일 주간거래를 누락했다.
    if matches!(trading_day.weekday(), Weekday::Sat | Weekday::Sun) {
        code = CLOSED;
    }
    UsSessionState {
        code,
        label: label_for(code),
        open: code != CLOSED,
        et_date: date.format("%Y-%m-%d").to_string(),
        et_time,
        trading_date: trading_day.format("%Y-%m-%d").to_string(),
    }
}

/// **피드/차트가 실어 준 현지 날짜·시각**으로 세션을 판정한다. 타임존 변환도
/// 서머타임 분기도 타지 않는다 — LS 가 `date`+`loctime`(차트) / `ovsdate`+`trdtm`
/// (체결)을 그대로 주기 때문에 가능하고, 이게 이 경로의 존재 이유다.
///
/// `et_date` 는 `"20260807"`/`"2026-08-07"`, `et_time` 은 `"175952"`/`"17:59:52"`/
/// `"1759"` 를 받는다. 파싱 실패면 `None`.
pub fn from_local(et_date: &str, et_time: &str) -> Option<UsSessionState> {
    let date = parse_local_date(et_date)?;
    let (minute_of_day, sec) = parse_local_time(et_time)?;
    let formatted = format!(
        "{:02}:{:02}:{:02}",
        minute_of_day / 60,
        minute_of_day % 60,
        sec
    );
    Some(from_parts(date, minute_of_day, formatted))
}

/// **절대 시각**에서 세션을 판정한다. 현지 시각이 페이로드에 없는 경로(시계 기반)
/// 전용이다 — `date`/`loctime` 이 있으면 [`from_local`] 이 항상 더 정확하다.
pub fn at(utc_ts: i64) -> UsSessionState {
    let local = local_naive_from_epoch(utc_ts);
    let minute_of_day = local
        .time()
        .signed_duration_since(chrono::NaiveTime::MIN)
        .num_minutes() as i32;
    from_parts(
        local.date(),
        minute_of_day,
        local.time().format("%H:%M:%S").to_string(),
    )
}

/// `YYYYMMDD` / `YYYY-MM-DD` / `YYYY/MM/DD` → 날짜.
fn parse_local_date(v: &str) -> Option<NaiveDate> {
    let s: String = v
        .trim()
        .chars()
        .filter(|c| *c != '-' && *c != '/')
        .collect();
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(
        s[0..4].parse().ok()?,
        s[4..6].parse().ok()?,
        s[6..8].parse().ok()?,
    )
}

/// `HHMMSS` / `HH:MM:SS` / `HHMM` → (자정 기준 분, 초).
fn parse_local_time(v: &str) -> Option<(i32, u32)> {
    let mut s: String = v.trim().chars().filter(|c| *c != ':').collect();
    if s.len() == 4 {
        s.push_str("00");
    }
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h: u32 = s[0..2].parse().ok()?;
    let m: u32 = s[2..4].parse().ok()?;
    let sec: u32 = s[4..6].parse().ok()?;
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    Some(((h * 60 + m) as i32, sec))
}

// ---------------------------------------------------------------------------
// ET(America/New_York) ↔ epoch
//
// Rust 쪽에는 tzdata 크레이트가 없다(Cargo.toml 에 chrono-tz 미포함, 오프라인
// 빌드라 추가 시 vendoring 이 필요하다). 대신 `America/New_York` 의 **현행 규칙**을
// 그대로 구현한다 — 고정 오프셋 하드코딩이 아니며, 계약본의 DST 케이스가
// EDT/EST 양쪽과 전환 가장자리를 실제로 검증한다.
// ---------------------------------------------------------------------------

/// 미 동부 표준시(EST) = UTC-5.
const EST_OFFSET_SECONDS: i64 = -5 * 3600;
/// 미 동부 일광절약시(EDT) = UTC-4.
const EDT_OFFSET_SECONDS: i64 = -4 * 3600;

/// 이 UTC 순간이 미 동부 일광절약시(EDT) 구간인가.
///
/// `chrono_tz::America::New_York` 의 실제 오프셋으로 판정하므로 2007년 이전
/// (4월 첫째 일요일~10월 마지막 일요일) 규칙도 포함한다.
pub fn is_daylight_time(utc_ts: i64) -> bool {
    use chrono::{Offset, TimeZone};
    let Some(dt) = chrono::DateTime::from_timestamp(utc_ts, 0) else {
        return false;
    };
    let offset = chrono_tz::America::New_York
        .offset_from_utc_datetime(&dt.naive_utc())
        .fix()
        .local_minus_utc();
    i64::from(offset) == EDT_OFFSET_SECONDS
}

/// 절대 epoch → ET 현지 벽시계.
pub fn local_naive_from_epoch(utc_ts: i64) -> NaiveDateTime {
    let offset = if is_daylight_time(utc_ts) {
        EDT_OFFSET_SECONDS
    } else {
        EST_OFFSET_SECONDS
    };
    chrono::DateTime::from_timestamp(utc_ts + offset, 0)
        .map(|dt| dt.naive_utc())
        .unwrap_or_default()
}

/// ET 현지 벽시계 → **절대 epoch(초)**.
///
/// 국장용 [`crate::candle_time::kst_naive_to_epoch`] 를 미장 값에 쓰면 13/14시간
/// 어긋나고 그 오차가 DST 로 바뀐다 — 프론트 `toKstTimestamp` 버그의 서버 재현이
/// 되므로 미장 봉은 반드시 이 함수를 쓴다.
///
/// 전환 가장자리:
/// - **가을 중복**(11월 첫 일요일 01:00~01:59 는 두 번 온다): 먼저 오는 EDT 를 택한다.
///   이 구간은 항상 일요일 새벽이라 금 20:00 ET 마감~일 20:00 ET 개시 사이 주말 휴장
///   (LS 주간거래·야간 ATS 모두 0회 개장, 15 U.S.C. § 260a)에 있으므로 어느 쪽을 택해도
///   개장 봉의 왕복에는 영향이 없다 — 개장 세션 시각은 모호 구간과 겹치지 않는다.
/// - **봄 갭**(3월 둘째 일요일 02:00~02:59 는 존재하지 않는다): EDT 로 정규화한다.
///   LS 가 없는 시각의 봉을 줄 리는 없지만, 조용히 0 을 반환하지 않게 정의해 둔다.
pub fn local_naive_to_epoch(naive: NaiveDateTime) -> i64 {
    let as_if_utc = naive.and_utc().timestamp();
    let cand_edt = as_if_utc - EDT_OFFSET_SECONDS;
    if is_daylight_time(cand_edt) {
        return cand_edt;
    }
    let cand_est = as_if_utc - EST_OFFSET_SECONDS;
    if !is_daylight_time(cand_est) {
        return cand_est;
    }
    cand_edt
}

/// LS 가 준 현지 `YYYYMMDD` + `HHMMSS` → 절대 epoch(초). 형식이 깨졌으면 0.
///
/// 시각이 비어 있으면(일봉 계열) 그 날짜의 **UTC 자정**을 쓴다 — 국장 일봉 규약
/// (`ls_rest::parse_yyyymmdd`)과 같아야 `toISOString().slice(0,10)` 으로 날짜를
/// 뽑는 차트에서 하루가 밀리지 않는다.
pub fn local_yyyymmdd_hhmmss_to_epoch(date: &str, time: &str) -> i64 {
    let Some(d) = parse_local_date(date) else {
        return 0;
    };
    match parse_local_time(time) {
        Some((minute_of_day, sec)) => d
            .and_hms_opt(
                (minute_of_day / 60) as u32,
                (minute_of_day % 60) as u32,
                sec,
            )
            .map(local_naive_to_epoch)
            .unwrap_or(0),
        None => d
            .and_hms_opt(0, 0, 0)
            .map(|dt| dt.and_utc().timestamp())
            .unwrap_or(0),
    }
}

/// 절대 epoch → LS 원문과 **같은 형식**의 현지 벽시계 쌍 `(YYYYMMDD, HHMMSS)`.
///
/// [`local_yyyymmdd_hhmmss_to_epoch`] 의 역함수다. 봉 라벨을 끝→시작으로 되돌릴 때
/// 문자열을 직접 빼면 자정·월말·DST 를 전부 다시 구현하게 되므로, epoch 에서 한 번에
/// 만든다 — 봄 갭(존재하지 않는 벽시계)이 결과로 나올 수 없다는 것도 이 방향의
/// 이점이다(epoch 는 항상 실재하는 순간이다).
pub fn local_yyyymmdd_hhmmss_from_epoch(utc_ts: i64) -> (String, String) {
    let local = local_naive_from_epoch(utc_ts);
    (
        local.format("%Y%m%d").to_string(),
        local.format("%H%M%S").to_string(),
    )
}

/// ET 현지 오늘 날짜(`YYYYMMDD`). 미장 차트 조회 구간의 기본 상한이다 — KST 오늘을
/// 쓰면 KST 09시~자정 사이에 미장 당일이 통째로 빠지거나 하루 앞서 나간다.
pub fn today_local_yyyymmdd() -> String {
    local_naive_from_epoch(chrono::Utc::now().timestamp())
        .format("%Y%m%d")
        .to_string()
}

/// `YYYYMMDD` → `YYYY-MM-DD`. 형식이 깨졌으면 원문 그대로(거래일 표기 통일용).
pub fn hyphenate_yyyymmdd(date: &str) -> String {
    match parse_local_date(date) {
        Some(d) => d.format("%Y-%m-%d").to_string(),
        None => date.trim().to_string(),
    }
}

/// `YYYYMMDD` 를 `days` 일 뒤로 민 값. 형식이 깨졌으면 원문 그대로.
pub fn shift_yyyymmdd(date: &str, days: i64) -> String {
    match parse_local_date(date) {
        Some(d) => (d + Duration::days(days)).format("%Y%m%d").to_string(),
        None => date.trim().to_string(),
    }
}

// ---------------------------------------------------------------------------
// 브로커 주문창 — 시장 세션과 **다른 축**
//
// 시장 세션(`at`)은 시장 사실이고, 브로커 주문창은 브로커 정책이다. 키움은
// 2026-12-07 시행 미국주식 23시간 30분 거래에서도 ET 20:00~20:30 정산 공백이
// 있고(공지 seqid=70), 원장 `ord_dt`/`bus_dt` 는 ET 20:30 에 다음 날로 넘어간다
// (seqid=71). 표의 정본은 계약본 `broker_order_windows` 이며, 미등록 브로커는
// fail-closed 다. 정본 파일은 us-broker-order-window-contract.json 이다.
//
// 실제 소비자는 WTS 게이트웨이(watch_bot·order_execution_window)다 — BT 백테스트
// 바이너리에는 아직 직접 소비자가 없어 dead_code 경고가 나므로 진입점에
// allow(dead_code) 를 붙인다. 계약 테스트는 test 빌드에서 전 필드를 쓴다.
// ---------------------------------------------------------------------------

/// 원장 주문일자(ord_dt) 롤오버 규칙.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum OrderDateRolloverMode {
    /// ET 벽시계 분이 `rollover_et_min` 이상이면 익일.
    EtMinute,
    /// 롤오버 없이 ET 날짜 그대로.
    EtDate,
}

/// 주문일자 롤오버 한 줄.
///
/// `effective_from`(YYYY-MM-DD)부터는 `mode`/`rollover_et_min`(신 규칙)을, 그
/// 이전 거래일에는 `legacy_mode`/`legacy_rollover_et_min`(구 규칙)을 쓴다.
/// 비교 기준은 **session.trading_date** 다 — 시행 첫날 아침(ET 전날 20:15)부터
/// 신 규칙이 적용되어야 과거 대사 창이 하루 어긋나지 않는다.
#[derive(Debug, Clone, Copy)]
pub struct OrderDateRollover {
    pub mode: OrderDateRolloverMode,
    pub rollover_et_min: Option<i32>,
    pub effective_from: Option<&'static str>,
    pub legacy_mode: Option<OrderDateRolloverMode>,
    pub legacy_rollover_et_min: Option<i32>,
}

/// 브로커별 주문창 정책(계약본과 같은 필드 집합).
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct BrokerOrderPolicy {
    pub source: &'static str,
    pub daytime_enabled: bool,
    pub daytime_start_et_min: Option<i32>,
    pub daytime_start_kst_min: Option<i32>,
    pub daytime_end_et_min: Option<i32>,
    pub premarket_enabled: bool,
    pub regular_enabled: bool,
    pub after_enabled: bool,
    pub after_end_et_min: Option<i32>,
    pub after_end_kst_min: Option<i32>,
    pub order_date_rollover: OrderDateRollover,
}

/// 계약본 `broker_order_windows` 의 Rust 사본. 테스트가 같은 JSON 을 읽어
/// 1:1 동치를 강제한다.
pub const BROKER_ORDER_WINDOWS: [(&str, BrokerOrderPolicy); 4] = [
    (
        "kiwoom",
        BrokerOrderPolicy {
            source: "kiwoom notice seqid=70 (2026-12-03, effective 2026-12-07) & seqid=71 (2026-12-04)",
            daytime_enabled: true,
            daytime_start_et_min: Some(1230),
            daytime_start_kst_min: None,
            daytime_end_et_min: Some(240),
            premarket_enabled: true,
            regular_enabled: true,
            after_enabled: true,
            after_end_et_min: Some(1200),
            after_end_kst_min: None,
            order_date_rollover: OrderDateRollover {
                mode: OrderDateRolloverMode::EtMinute,
                rollover_et_min: Some(1230),
                effective_from: Some("2026-12-07"),
                legacy_mode: Some(OrderDateRolloverMode::EtMinute),
                legacy_rollover_et_min: Some(1200),
            },
        },
    ),
    (
        "kis",
        BrokerOrderPolicy {
            source: "kis notice 6caae658-bf12-462b-955a-e44d7770ccab (2026-12-02) & kis-us-reservation-contract.json",
            daytime_enabled: true,
            daytime_start_et_min: Some(1200),
            daytime_start_kst_min: Some(600),
            daytime_end_et_min: Some(240),
            premarket_enabled: true,
            regular_enabled: true,
            after_enabled: true,
            after_end_et_min: Some(1200),
            after_end_kst_min: None,
            order_date_rollover: OrderDateRollover {
                mode: OrderDateRolloverMode::EtDate,
                rollover_et_min: None,
                effective_from: None,
                legacy_mode: None,
                legacy_rollover_et_min: None,
            },
        },
    ),
    (
        "toss",
        BrokerOrderPolicy {
            source: "toss openapi 1.2.32 OrderCreateRequest.timeInForce.DAY",
            daytime_enabled: true,
            daytime_start_et_min: Some(1200),
            daytime_start_kst_min: None,
            daytime_end_et_min: Some(240),
            premarket_enabled: true,
            regular_enabled: true,
            after_enabled: true,
            after_end_et_min: Some(1200),
            after_end_kst_min: None,
            order_date_rollover: OrderDateRollover {
                mode: OrderDateRolloverMode::EtDate,
                rollover_et_min: None,
                effective_from: None,
                legacy_mode: None,
                legacy_rollover_et_min: None,
            },
        },
    ),
    (
        "ls",
        BrokerOrderPolicy {
            source: "ls overseas stock order official spec (daytime unsupported)",
            daytime_enabled: false,
            daytime_start_et_min: None,
            daytime_start_kst_min: None,
            daytime_end_et_min: None,
            premarket_enabled: true,
            regular_enabled: true,
            after_enabled: true,
            after_end_et_min: Some(1200),
            after_end_kst_min: None,
            order_date_rollover: OrderDateRollover {
                mode: OrderDateRolloverMode::EtDate,
                rollover_et_min: None,
                effective_from: None,
                legacy_mode: None,
                legacy_rollover_et_min: None,
            },
        },
    ),
];

/// 브로커 정책 조회. 미등록이면 `None` — 호출부는 fail-closed 로 다룬다.
#[allow(dead_code)]
pub fn broker_order_policy(provider: &str) -> Option<&'static BrokerOrderPolicy> {
    let provider = provider.trim();
    BROKER_ORDER_WINDOWS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(provider))
        .map(|(_, policy)| policy)
}

/// 한 순간의 브로커 주문창 판정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerOrderWindow {
    pub open: bool,
    pub daytime: bool,
    pub general: bool,
    pub phase: &'static str,
    /// `YYYY-MM-DD` — 원장 ord_dt/bus_dt 대사용.
    pub order_date: String,
}

fn et_minute_of_day(utc_ts: i64) -> i32 {
    let local = local_naive_from_epoch(utc_ts);
    local.time().hour() as i32 * 60 + local.time().minute() as i32
}

/// 거래일의 브로커 주간거래 시작(절대 epoch). ET 시작과 KST 시작 중 늦은 쪽이다.
/// 미등록/비활성 브로커면 `None` — 후보 창에 넣지 않는다.
#[allow(dead_code)]
pub fn broker_daytime_start_utc(provider: &str, trading_date: NaiveDate) -> Option<i64> {
    let policy = broker_order_policy(provider)?;
    if !policy.daytime_enabled {
        return None;
    }
    let start_min = policy.daytime_start_et_min?;
    let prev = trading_date - Duration::days(1);
    let mut start = prev
        .and_hms_opt((start_min / 60) as u32, (start_min % 60) as u32, 0)
        .map(local_naive_to_epoch)?;
    if let Some(kst_min) = policy.daytime_start_kst_min {
        // 한국 표준시는 UTC+9 고정(서머타임 없음).
        let kst_start = trading_date
            .and_hms_opt((kst_min / 60) as u32, (kst_min % 60) as u32, 0)?
            .and_utc()
            .timestamp()
            - crate::util::KST_OFFSET_SECS;
        start = start.max(kst_start);
    }
    Some(start)
}

fn broker_daytime_end_utc(policy: &BrokerOrderPolicy, trading_date: NaiveDate) -> Option<i64> {
    let end_min = policy.daytime_end_et_min?;
    trading_date
        .and_hms_opt((end_min / 60) as u32, (end_min % 60) as u32, 0)
        .map(local_naive_to_epoch)
}

fn broker_order_date(provider: &str, utc_ts: i64) -> Option<String> {
    let policy = broker_order_policy(provider)?;
    let local = local_naive_from_epoch(utc_ts);
    let session = at(utc_ts);
    let rollover = policy.order_date_rollover;
    // 시행일 분기는 et_date 가 아니라 거래일 기준이다. 시행 첫날 아침
    // (ET 전날 20:15, trading_date=시행일)부터 신 규칙이어야 한다.
    let use_legacy = rollover
        .effective_from
        .is_some_and(|effective| session.trading_date.as_str() < effective);
    let mode = if use_legacy {
        rollover.legacy_mode.unwrap_or(OrderDateRolloverMode::EtDate)
    } else {
        rollover.mode
    };
    let threshold = if use_legacy {
        rollover.legacy_rollover_et_min
    } else {
        rollover.rollover_et_min
    };
    let date = local.date()
        + if mode == OrderDateRolloverMode::EtMinute
            && threshold.is_some_and(|minute| et_minute_of_day(utc_ts) >= minute)
        {
            Duration::days(1)
        } else {
            Duration::days(0)
        };
    Some(date.format("%Y-%m-%d").to_string())
}

/// 원장 주문일자(`YYYYMMDD`). 미등록 브로커면 `None`.
#[allow(dead_code)]
pub fn broker_order_date_yyyymmdd(provider: &str, utc_ts: i64) -> Option<String> {
    broker_order_date(provider, utc_ts).map(|date| date.replace('-', ""))
}

/// `(provider, 현재 순간)` 의 브로커 주문창 판정. 시장 세션이 닫혔거나 브로커가
/// 그 세션 주문을 받지 않으면 `open=false` 다.
#[allow(dead_code)]
pub fn broker_order_window_at(provider: &str, utc_ts: i64) -> BrokerOrderWindow {
    let session = at(utc_ts);
    let mut window = BrokerOrderWindow {
        open: false,
        daytime: false,
        general: false,
        phase: CLOSED,
        order_date: broker_order_date(provider, utc_ts).unwrap_or_else(|| session.et_date.clone()),
    };
    let Some(policy) = broker_order_policy(provider) else {
        return window;
    };
    if !session.open {
        return window;
    }
    match session.code {
        DAYTIME => {
            if !policy.daytime_enabled {
                return window;
            }
            let Ok(trading_date) =
                NaiveDate::parse_from_str(&session.trading_date, "%Y-%m-%d")
            else {
                return window;
            };
            let (Some(start), Some(end)) = (
                broker_daytime_start_utc(provider, trading_date),
                broker_daytime_end_utc(policy, trading_date),
            ) else {
                return window;
            };
            if utc_ts >= start && utc_ts < end {
                window.open = true;
                window.daytime = true;
                window.phase = DAYTIME;
            }
        }
        PREMARKET => {
            if !policy.premarket_enabled {
                return window;
            }
            window.open = true;
            window.general = true;
            window.phase = PREMARKET;
        }
        REGULAR => {
            if !policy.regular_enabled {
                return window;
            }
            window.open = true;
            window.general = true;
            window.phase = REGULAR;
        }
        AFTER => {
            if !policy.after_enabled {
                return window;
            }
            if policy
                .after_end_et_min
                .is_some_and(|end| et_minute_of_day(utc_ts) >= end)
            {
                return window;
            }
            if let Some(end) = policy.after_end_kst_min {
                let kst_minute = ((utc_ts + crate::util::KST_OFFSET_SECS).rem_euclid(86_400) / 60) as i32;
                if kst_minute >= end {
                    return window;
                }
            }
            window.open = true;
            window.general = true;
            window.phase = AFTER;
        }
        _ => {}
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn et(y: i32, m: u32, d: u32, hh: u32, mi: u32, ss: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|nd| nd.and_hms_opt(hh, mi, ss))
            .expect("et")
    }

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

pub(crate) fn period_start(date: NaiveDate, period: &str) -> Result<NaiveDate> {
    Ok(match period {
        "D" => date,
        "W" => date - chrono::Duration::days(i64::from(date.weekday().num_days_from_monday())),
        "M" => date.with_day(1).context("invalid_period")?,
        "Y" => NaiveDate::from_ymd_opt(date.year(), 1, 1).context("invalid_period")?,
        _ => bail!("unsupported_forming_request"),
    })

}

pub fn full_session_settled_date(now_ts: i64) -> String {
    let local = crate::us_session::local_naive_from_epoch(now_ts);
    let minute_of_day = local.time().hour() as i32 * 60 + local.time().minute() as i32;
    let date = if minute_of_day >= 20 * 60 {
        local.date()
    } else {
        local.date() - Duration::days(1)
    };
    last_weekday_on_or_before(date)
        .format("%Y-%m-%d")
        .to_string()
}

pub(crate) fn last_weekday_on_or_before(mut date: NaiveDate) -> NaiveDate {
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date -= Duration::days(1);
    }
    date
}
