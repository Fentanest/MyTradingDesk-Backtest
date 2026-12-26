//! Shared pure US session schedule, ET<->epoch conversion, and broker order window rules
//! (0-diff WTS + BT). No network, filesystem, or environment I/O lives here.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike, Weekday};

/// Canonical timezone name matching contracts/us-session-contract.json.
pub const ZONE_NAME: &str = "America/New_York";

/// Screen notice explaining time-window-only session classification.
pub const SESSION_WINDOW_NOTE: &str =
    "세션은 현지(ET) 시각 창으로만 자른다. LS 는 주간거래/프리/정규/애프터를 같은 \
     채널·같은 exchcd(81/82)로 싣고 세션 필드를 주지 않으므로, 겹치는 구간의 \
     거래소 귀속은 판정하지 않는다. 봉은 구간 시작 시각으로 라벨하고 그 시작 \
     순간으로 세션을 판정한다(반열림 [시작,끝) 창). 주간거래 봉은 ET 20:00부터다\
     (LS g3203 s_time=200000 이 확인해 준다) — KIS 주간거래 주문 접수는 \
     KST 10:00(≈ET 21:00 EDT)부터라 앞 한 시간은 조회만 되고 주문은 안 된다.";

#[allow(dead_code)]
pub const BAR_LABELING: &str = "interval_start";

#[allow(dead_code)]
pub const BAR_LABELING_NOTE: &str =
    "봉의 ts/local_time 은 구간 **시작** 시각이다(구간은 [ts, ts_end) 반열림). \
     LS g3203 원문은 끝 시각 라벨이라 서버가 한 주기만큼 되돌려 실어 준다 — \
     원문 끝 라벨은 local_time_end/ts_end 로 함께 나간다. 국장 피드·게이트웨이 \
     집계·KIS 차트가 모두 시작 라벨이라 규약을 하나로 맞춘 것이다.";

pub const CLOSED: &str = "closed";
pub const DAYTIME: &str = "daytime";
pub const PREMARKET: &str = "premarket";
pub const REGULAR: &str = "regular";
pub const AFTER: &str = "after";

const PREMARKET_START_MIN: i32 = 4 * 60; // 04:00
pub(crate) const REGULAR_START_MIN: i32 = 9 * 60 + 30; // 09:30
const AFTER_START_MIN: i32 = 16 * 60; // 16:00
const DAYTIME_START_MIN: i32 = 20 * 60; // 20:00
pub(crate) const MINUTES_PER_DAY: i32 = 24 * 60;

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Window {
    pub code: &'static str,
    pub label: &'static str,
    pub start_min: i32,
    pub end_min: i32,
}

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

pub(crate) const SESSION_BOUNDARY_MINUTES: [i32; 4] = [
    PREMARKET_START_MIN,
    REGULAR_START_MIN,
    AFTER_START_MIN,
    DAYTIME_START_MIN,
];

pub const DAYTIME_START_LOCAL: &str = "200000";

/// True when an N-minute midnight-anchored ET grid divides every session boundary cleanly.
pub fn session_grid_exact(ncnt: u32) -> bool {
    if ncnt == 0 {
        return false;
    }
    SESSION_BOUNDARY_MINUTES
        .iter()
        .all(|m| m % (ncnt as i32) == 0)
}

pub const SESSION_EXACT_BASIS: &str = "grid_alignment(assumed_midnight_anchor)";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsSessionState {
    pub code: &'static str,
    pub label: &'static str,
    pub open: bool,
    pub et_date: String,
    pub et_time: String,
    pub trading_date: String,
}

pub fn label_for(code: &str) -> &'static str {
    for w in WINDOWS {
        if w.code == code {
            return w.label;
        }
    }
    "장 마감"
}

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

pub(crate) fn code_for_minute(minute_of_day: i32) -> &'static str {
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

pub(crate) fn from_parts(date: NaiveDate, minute_of_day: i32, et_time: String) -> UsSessionState {
    let trading_day = if minute_of_day >= DAYTIME_START_MIN {
        date + Duration::days(1)
    } else {
        date
    };
    let mut code = code_for_minute(minute_of_day);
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

pub(crate) fn parse_local_date(v: &str) -> Option<NaiveDate> {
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

pub(crate) fn parse_local_time(v: &str) -> Option<(i32, u32)> {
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

const EST_OFFSET_SECONDS: i64 = -5 * 3600;
const EDT_OFFSET_SECONDS: i64 = -4 * 3600;

/// True when utc_ts falls inside America/New_York daylight saving time (EDT).
pub fn is_daylight_time(utc_ts: i64) -> bool {
    let Some(dt) = chrono::DateTime::from_timestamp(utc_ts, 0) else {
        return false;
    };
    let offset = chrono_tz::America::New_York
        .offset_from_utc_datetime(&dt.naive_utc())
        .fix()
        .local_minus_utc();
    i64::from(offset) == EDT_OFFSET_SECONDS
}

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

pub fn local_yyyymmdd_hhmmss_from_epoch(utc_ts: i64) -> (String, String) {
    let local = local_naive_from_epoch(utc_ts);
    (
        local.format("%Y%m%d").to_string(),
        local.format("%H%M%S").to_string(),
    )
}

pub fn hyphenate_yyyymmdd(date: &str) -> String {
    match parse_local_date(date) {
        Some(d) => d.format("%Y-%m-%d").to_string(),
        None => date.trim().to_string(),
    }
}

pub fn shift_yyyymmdd(date: &str, days: i64) -> String {
    match parse_local_date(date) {
        Some(d) => (d + Duration::days(days)).format("%Y%m%d").to_string(),
        None => date.trim().to_string(),
    }
}

// --- Broker order windows (separate policy axis from market sessions) -------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum OrderDateRolloverMode {
    EtMinute,
    EtDate,
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct OrderDateRollover {
    pub mode: OrderDateRolloverMode,
    pub rollover_et_min: Option<i32>,
    pub effective_from: Option<&'static str>,
    pub legacy_mode: Option<OrderDateRolloverMode>,
    pub legacy_rollover_et_min: Option<i32>,
}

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

#[allow(dead_code)]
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

#[allow(dead_code)]
pub fn broker_order_policy(provider: &str) -> Option<&'static BrokerOrderPolicy> {
    let provider = provider.trim();
    BROKER_ORDER_WINDOWS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(provider))
        .map(|(_, policy)| policy)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct BrokerOrderWindow {
    pub open: bool,
    pub daytime: bool,
    pub general: bool,
    pub phase: &'static str,
    pub order_date: String,
}

#[allow(dead_code)]
fn et_minute_of_day(utc_ts: i64) -> i32 {
    let local = local_naive_from_epoch(utc_ts);
    local.time().hour() as i32 * 60 + local.time().minute() as i32
}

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
        let kst_start = trading_date
            .and_hms_opt((kst_min / 60) as u32, (kst_min % 60) as u32, 0)?
            .and_utc()
            .timestamp()
            - crate::util::KST_OFFSET_SECS;
        start = start.max(kst_start);
    }
    Some(start)
}

#[allow(dead_code)]
pub(crate) fn broker_daytime_end_utc(
    policy: &BrokerOrderPolicy,
    trading_date: NaiveDate,
) -> Option<i64> {
    let end_min = policy.daytime_end_et_min?;
    trading_date
        .and_hms_opt((end_min / 60) as u32, (end_min % 60) as u32, 0)
        .map(local_naive_to_epoch)
}

#[allow(dead_code)]
pub(crate) fn broker_order_date(provider: &str, utc_ts: i64) -> Option<String> {
    let policy = broker_order_policy(provider)?;
    let local = local_naive_from_epoch(utc_ts);
    let session = at(utc_ts);
    let rollover = policy.order_date_rollover;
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

#[allow(dead_code)]
pub fn broker_order_date_yyyymmdd(provider: &str, utc_ts: i64) -> Option<String> {
    broker_order_date(provider, utc_ts).map(|date| date.replace('-', ""))
}

#[allow(dead_code)]
pub fn broker_order_window_at(provider: &str, utc_ts: i64) -> BrokerOrderWindow {
    let session = at(utc_ts);
    let mut window = BrokerOrderWindow {
        open: false,
        daytime: false,
        general: false,
        phase: CLOSED,
        order_date: broker_order_date(provider, utc_ts)
            .unwrap_or_else(|| session.et_date.clone()),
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
            let Ok(trading_date) = NaiveDate::parse_from_str(&session.trading_date, "%Y-%m-%d")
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
                let kst_minute =
                    ((utc_ts + crate::util::KST_OFFSET_SECS).rem_euclid(86_400) / 60) as i32;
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

pub(crate) fn last_weekday_on_or_before(mut date: NaiveDate) -> NaiveDate {
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date -= Duration::days(1);
    }
    date
}

pub(crate) fn settled_date_at_et_cutoff(now_ts: i64, cutoff_minute_of_day: i32) -> String {
    let local = local_naive_from_epoch(now_ts);
    let minute_of_day = local.time().hour() as i32 * 60 + local.time().minute() as i32;
    let date = if minute_of_day >= cutoff_minute_of_day {
        local.date()
    } else {
        local.date() - Duration::days(1)
    };
    last_weekday_on_or_before(date)
        .format("%Y-%m-%d")
        .to_string()
}

pub fn full_session_settled_date(now_ts: i64) -> String {
    settled_date_at_et_cutoff(now_ts, 20 * 60)
}
