//! Shared pure overseas-chart helpers (0-diff WTS + BT).
//!
//! No network, filesystem, or environment I/O lives in this module.

use crate::ls_rest::OverseasCandle;
use crate::us_session;
use chrono::Timelike;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

// --- Native / finality / bucket helpers -------------------------------------

/// Merge store and live daily-family candles by calendar bucket key (live wins).
pub(crate) fn merge_daily_by_bucket(
    store: Vec<OverseasCandle>,
    live: Vec<OverseasCandle>,
    period: &str,
) -> Vec<OverseasCandle> {
    if live.is_empty() {
        return store;
    }
    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    let live_buckets: HashSet<(i32, u32, u32)> = live
        .iter()
        .filter_map(|c| crate::series_fetch::calendar_bucket_key(c.ts, &timeframe))
        .collect();
    let mut out: Vec<OverseasCandle> = store
        .into_iter()
        .filter(|c| {
            crate::series_fetch::calendar_bucket_key(c.ts, &timeframe)
                .is_none_or(|k| !live_buckets.contains(&k))
        })
        .collect();
    out.extend(live);
    out.sort_by_key(|c| c.ts);
    out.dedup_by_key(|c| c.ts);
    out
}

pub(crate) fn next_us_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        if us_session::at(probe).open {
            return probe;
        }
        probe += 60;
    }
    now + 6 * 3600
}

pub(crate) fn next_regular_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        let session = us_session::at(probe);
        if session.open && session.code == us_session::REGULAR {
            return probe;
        }
        probe += 60;
    }
    now + 24 * 3600
}

pub(crate) fn current_bar_finality(
    period: &str,
    ncnt: Option<u32>,
    exists: bool,
    now: i64,
) -> String {
    if !exists {
        return String::new();
    }
    if ncnt.is_some() || period != "D" {
        return "forming".to_string();
    }
    let local = us_session::local_naive_from_epoch(now);
    let minute = local.time().hour() * 60 + local.time().minute();
    if minute < 16 * 60 {
        "forming"
    } else {
        "provisional"
    }
    .to_string()
}

// --- Parameter / window / exchange-basis helpers ----------------------------

/// Map requested exchange token to LS exchcd (81=NYSE/AMEX, 82=NASDAQ).
pub(crate) fn normalize_exchcd(raw: Option<&str>) -> &'static str {
    match raw
        .map(str::trim)
        .map(str::to_ascii_uppercase)
        .as_deref()
        .unwrap_or("")
    {
        "81" | "NYS" | "NYSE" | "AMS" | "AMEX" | "ARCA" | "US-NYSE" | "US-AMEX" => "81",
        _ => "82",
    }
}

pub(crate) static PROBED_EXCHCD: LazyLock<Mutex<HashMap<String, (Instant, &'static str)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) const PROBED_EXCHCD_TTL: Duration = Duration::from_secs(6 * 3600);

pub(crate) fn probed_exchcd(symbol: &str) -> Option<&'static str> {
    let memo = PROBED_EXCHCD.lock().ok()?;
    memo.get(symbol)
        .filter(|(at, _)| at.elapsed() < PROBED_EXCHCD_TTL)
        .map(|(_, exchcd)| *exchcd)
}

pub(crate) fn remember_probed_exchcd(symbol: &str, exchcd: &'static str) {
    if let Ok(mut memo) = PROBED_EXCHCD.lock() {
        memo.insert(symbol.to_string(), (Instant::now(), exchcd));
    }
}

/// Attach exchange_source basis and mark unavailable when basis is default/retry_empty.
pub(crate) fn with_exchange_basis(mut body: Value, basis: &str) -> Value {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("exchange_source".into(), json!(basis));
    }
    if basis == "default_nasdaq" || basis == "cross_axis_retry_empty" {
        crate::intraday_adapter::unavailable(&mut body, "invalid_producer_context");
    }
    body
}

/// Normalize period token into (optional minute ncnt, canonical period string).
pub(crate) fn normalize_period(raw: Option<&str>) -> (Option<u32>, &'static str) {
    let raw = raw.unwrap_or("").trim();
    let v = raw.to_ascii_uppercase();
    match v.as_str() {
        "D" | "1D" | "DAY" | "DAILY" => return (None, "D"),
        "W" | "1W" | "WEEK" | "WEEKLY" => return (None, "W"),
        "M" | "1MO" | "MONTH" | "MONTHLY" => return (None, "M"),
        "Y" | "1Y" | "YEAR" | "YEARLY" => return (None, "Y"),
        "1M" if raw.ends_with('M') => return (None, "M"),
        _ => {}
    }
    let digits: String = v
        .trim_end_matches("MIN")
        .trim_end_matches('M')
        .trim()
        .to_string();
    match digits.parse::<u32>() {
        Ok(n) if (1..=240).contains(&n) => (Some(n), "1m"),
        _ => (Some(1), "1m"),
    }
}

pub(crate) const DAILY_MAX_BACK_DAYS: i64 = 20_000;
pub(crate) const DAILY_LEGACY_DEFAULT_DAYS: u32 = 1_200;

/// Maximum calendar-day span covered by one 500-row page for daily-family periods.
pub(crate) fn daily_live_max_back(period: &str) -> i64 {
    match period {
        "W" => 3_500,
        "M" => 15_200,
        "Y" => 20_000,
        _ => 724,
    }
}

pub(crate) fn daily_default_back(period: &str) -> i64 {
    let pages = if period == "D" { 2 } else { 1 };
    (daily_live_max_back(period) * pages).min(DAILY_MAX_BACK_DAYS)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DailyWindows {
    pub(crate) explicit_days: Option<u32>,
    pub(crate) explicit_sdate: Option<String>,
    pub(crate) guard_sdate: String,
    pub(crate) fetch_sdate: String,
    pub(crate) store_floor: Option<i64>,
}

pub(crate) fn daily_windows(period: &str, edate: &str, days_arg: Option<u32>) -> DailyWindows {
    let explicit_days = days_arg.map(|d| d.clamp(1, DAILY_MAX_BACK_DAYS as u32));
    let explicit_sdate = explicit_days.map(|d| us_session::shift_yyyymmdd(edate, -(d as i64)));
    let guard_sdate = explicit_sdate
        .clone()
        .unwrap_or_else(|| us_session::shift_yyyymmdd(edate, -(DAILY_LEGACY_DEFAULT_DAYS as i64)));
    let fetch_sdate = explicit_sdate
        .clone()
        .unwrap_or_else(|| us_session::shift_yyyymmdd(edate, -daily_default_back(period)));
    let store_floor = explicit_sdate.as_deref().map(|s| store_floor_ts(s, false));
    DailyWindows {
        explicit_days,
        explicit_sdate,
        guard_sdate,
        fetch_sdate,
        store_floor,
    }
}

#[allow(dead_code)]
pub(crate) fn daily_read_cap_reason(max_pages: u32) -> String {
    format!(
        "읽기 페이지 상한 {max_pages}p(최대 {}행)에 걸렸다 — LS 에 더 남아 있을 수 있다. \
         이 종목·주기가 백필되면 스토어에서 전량 나가고 이 상한은 경로에서 사라진다.",
        max_pages as u64 * crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS as u64
    )
}

pub(crate) fn minute_read_cap_reason(max_pages: u32, days: u32) -> String {
    format!(
        "요청 폭 {days}거래일을 읽기 페이지 상한 {max_pages}p 안에서 못 채웠다 — \
         LS 에 더 남아 있을 수 있다."
    )
}

pub(crate) fn default_limit(ncnt: Option<u32>) -> usize {
    if ncnt.is_some() {
        3_000
    } else {
        20_000
    }
}

pub(crate) fn official_daily_live_leg_allowed(period: &str, now_ts: i64) -> bool {
    if period != "D" {
        return true;
    }
    matches!(
        us_session::at(now_ts).code,
        us_session::REGULAR | us_session::AFTER
    )
}

pub(crate) fn normalize_chart_session(
    ncnt: Option<u32>,
    token: Option<&'static str>,
) -> Option<&'static str> {
    match token {
        Some(code)
            if ncnt.is_some()
                && matches!(
                    code,
                    us_session::PREMARKET | us_session::REGULAR | us_session::AFTER
                ) =>
        {
            None
        }
        _ => token,
    }
}

pub(crate) fn store_floor_ts(sdate: &str, minute: bool) -> i64 {
    if minute {
        us_session::local_yyyymmdd_hhmmss_to_epoch(sdate, "000000")
    } else {
        us_session::local_yyyymmdd_hhmmss_to_epoch(sdate, "")
    }
}

// --- Render helpers ---------------------------------------------------------

pub(crate) fn candle_json(
    c: &OverseasCandle,
    span_secs: Option<i64>,
    origin: Option<&str>,
) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("ts".into(), json!(c.ts));
    obj.insert("local_date".into(), json!(c.local_date));
    obj.insert("local_time".into(), json!(c.local_time));
    obj.insert("trading_date".into(), json!(c.trading_date));
    obj.insert("session".into(), json!(c.session));
    if let Some(span) = span_secs {
        if !c.local_time.is_empty() {
            let ts_end = c.ts + span;
            let (end_date, end_time) = us_session::local_yyyymmdd_hhmmss_from_epoch(ts_end);
            obj.insert("ts_end".into(), json!(ts_end));
            obj.insert("local_date_end".into(), json!(end_date));
            obj.insert("local_time_end".into(), json!(end_time));
        }
    }
    obj.insert("open".into(), json!(c.open));
    obj.insert("high".into(), json!(c.high));
    obj.insert("low".into(), json!(c.low));
    obj.insert("close".into(), json!(c.close));
    obj.insert("volume".into(), json!(c.volume));
    obj.insert("amount".into(), json!(c.amount));
    if let Some(origin) = origin {
        obj.insert("origin".into(), json!(origin));
    }
    Value::Object(obj)
}

pub(crate) fn daytime_window_source(market_open_local: &str) -> Value {
    let s_time = market_open_local.trim();
    let confirmed = s_time == us_session::DAYTIME_START_LOCAL;
    json!({
        "start_local": us_session::DAYTIME_START_LOCAL,
        "basis": if confirmed { "ls_g3203_s_time" } else { "contract_table_only" },
        "ls_s_time": s_time,
        "confirmed_by_ls_header": confirmed,
        "note": "주간거래 봉은 ET 20:00(=LS s_time)부터다. KIS 주간거래(BAQ/BAY/BAA) \
                 주문 접수는 KST 10:00(≈ET 21:00 EDT / 22:00 EST) 개시라 앞 한 시간은 \
                 조회만 되고 주문은 안 된다 — 그건 브로커 주문 창이지 시장 경계가 \
                 아니라서 세션 표에 넣지 않는다(실측 2026-08-06~07 AAPL: LS ET \
                 20:03~03:21 / KIS BAQ ET 21:00~03:54).",
    })
}

pub(crate) fn market_hours_note(
    market_open_local: &str,
    market_close_local: &str,
    verbose: bool,
) -> String {
    let open = market_open_local.trim();
    let close = market_close_local.trim();
    if open.is_empty() && close.is_empty() {
        return String::new();
    }
    let fmt = |v: &str| -> String {
        if v.len() == 6 {
            format!("{}:{}", &v[0..2], &v[2..4])
        } else {
            v.to_string()
        }
    };
    let overnight = open.len() == 6 && close.len() == 6 && close < open;
    let open_str = if open.is_empty() {
        "-".to_string()
    } else {
        fmt(open)
    };
    let close_str = if close.is_empty() {
        "-".to_string()
    } else {
        fmt(close)
    };
    let overnight_suffix = if overnight { "(익일)" } else { "" };
    if verbose {
        format!(
            "LS 헤더 장 운영 구간(현지 ET): 시작 {open_str} / 종료 {close_str}{overnight_suffix}. \
             헤더 밖 빈 슬롯의 원인은 별도 정책 증거가 없으면 미확인이다."
        )
    } else {
        format!("장 운영(ET) {open_str}~{close_str}{overnight_suffix}")
    }
}

// --- Regular daily quote-seed pure rules ------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredRegularDailySeed {
    pub(crate) trading_date: String,
    pub(crate) captured_at: String,
    pub(crate) ts: i64,
    pub(crate) open: f64,
    pub(crate) high: f64,
    pub(crate) low: f64,
    pub(crate) close: f64,
    pub(crate) volume: f64,
    pub(crate) amount: f64,
}

pub(crate) fn complete_daily_seed(seed: &StoredRegularDailySeed) -> bool {
    seed.close > 0.0
        && seed.open > 0.0
        && seed.high >= seed.open.max(seed.close)
        && seed.low > 0.0
        && seed.low <= seed.open.min(seed.close)
        && seed.volume > 0.0
}

pub(crate) fn json_f64(block: &Value, key: &str) -> f64 {
    block
        .get(key)
        .and_then(|value| {
            value.as_f64().or_else(|| {
                value
                    .as_str()
                    .and_then(|raw| raw.replace(',', "").trim().parse::<f64>().ok())
            })
        })
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

pub(crate) fn quote_seed_capture_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
) -> bool {
    period == "D" && include_today && session.open && session.code == us_session::REGULAR
}

pub(crate) fn quote_seed_overlay_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
    has_current_daily: bool,
    store_promoted: bool,
) -> bool {
    period == "D"
        && include_today
        && matches!(session.code, us_session::REGULAR | us_session::AFTER)
        && !has_current_daily
        && !store_promoted
}

pub(crate) fn quote_seed_outcome(
    overlay_allowed: bool,
    applied: bool,
    capture_failed: bool,
) -> &'static str {
    match (overlay_allowed, applied, capture_failed) {
        (false, _, _) => "not_applicable",
        (true, true, _) => "applied",
        (true, false, true) => "error",
        (true, false, false) => "no_row",
    }
}

pub(crate) fn quote_seed_from_g3101(payload: &Value, trading_date: &str) -> Option<OverseasCandle> {
    let block = payload.get("g3101OutBlock")?;
    let price = json_f64(block, "price");
    let open = json_f64(block, "open");
    let high = json_f64(block, "high");
    let low = json_f64(block, "low");
    let volume = json_f64(block, "volume");
    if !(price > 0.0
        && open > 0.0
        && high >= open.max(price)
        && low > 0.0
        && low <= open.min(price)
        && volume > 0.0)
    {
        return None;
    }
    let date = chrono::NaiveDate::parse_from_str(trading_date, "%Y-%m-%d").ok()?;
    let ts = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    Some(OverseasCandle {
        ts,
        local_date: trading_date.replace('-', ""),
        local_time: String::new(),
        trading_date: trading_date.to_string(),
        session: None,
        open,
        high,
        low,
        close: price,
        volume,
        amount: json_f64(block, "amount"),
    })
}
