//! Pure timeframe and calendar bucket helpers shared by history and realtime.
use chrono::{Datelike, Duration, NaiveDate, Weekday};

/// 국장 표준시(KST, UTC+9) 오프셋.
pub const KST_OFFSET_SECONDS: i64 = crate::util::KST_OFFSET_SECS;

/// KST 벽시계(연·월·일·시·분·초)를 **진짜 UTC epoch** 로 바꾼다.
///
/// KIS/LS 가 주는 `20260504` / `153000` 은 KST 벽시계다. 이를 `NaiveDateTime`
/// 으로 파싱해 `and_utc()` 하면 "이 값이 UTC 였다" 고 선언하는 셈이라 실제보다
/// 9시간 앞선 epoch 가 나온다. 그렇게 저장된 값은 `now()` 와 비교하는 순간
/// 어긋나고, 미장(ET + DST)을 같은 저장소에 넣으면 규약 자체가 성립하지 않는다.
///
/// 캔들·실체결 시각을 저장·비교·전달할 때 KST 벽시계를 절대 시각으로 변환한다.
pub fn kst_naive_to_epoch(naive: chrono::NaiveDateTime) -> i64 {
    naive.and_utc().timestamp() - KST_OFFSET_SECONDS
}

/// Parse a minute period token ("15m","5m",…) → interval minutes, or None when the
/// token is not a minute period (so daily "D"/"W"/"M"/"Y"/"1mo" stay daily).
pub fn minute_ncnt(period: &str) -> Option<u32> {
    period
        .trim()
        .to_lowercase()
        .strip_suffix('m')
        .and_then(|d| d.parse::<u32>().ok())
        .filter(|n| *n > 0)
}

pub(crate) fn normalize_signal_timeframe(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "1d".to_string();
    }
    // Track 4 invariant: eq_ignore_ascii_case already covers both exact cases;
    // accepted tokens and fallback-to-1d behavior stay unchanged.
    if trimmed.eq_ignore_ascii_case("d") {
        return "1d".to_string();
    }
    if trimmed.eq_ignore_ascii_case("w") {
        return "1w".to_string();
    }
    if trimmed == "M" {
        return "1mo".to_string();
    }
    if trimmed.eq_ignore_ascii_case("y") {
        return "1y".to_string();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "minute" | "intraday" | "min" | "1m" => "1m".to_string(),
        "3m" | "5m" | "10m" | "15m" | "30m" | "120m" | "240m" => trimmed.to_ascii_lowercase(),
        "60m" | "1h" => "60m".to_string(),
        "daily" | "day" | "1d" => "1d".to_string(),
        "weekly" | "week" | "1w" => "1w".to_string(),
        "monthly" | "month" | "mo" | "1mo" => "1mo".to_string(),
        "yearly" | "year" | "1y" => "1y".to_string(),
        _ => "1d".to_string(),
    }
}

pub(crate) fn calendar_bucket_key(ts: i64, signal_timeframe: &str) -> Option<(i32, u32, u32)> {
    let dt = chrono::DateTime::from_timestamp(ts, 0)?;
    let date = dt.date_naive();
    match normalize_signal_timeframe(signal_timeframe).as_str() {
        "1w" => {
            let iso = date.iso_week();
            Some((iso.year(), iso.week(), 0))
        }
        "1mo" => Some((date.year(), date.month(), 0)),
        "1y" => Some((date.year(), 0, 0)),
        _ => Some((date.year(), date.month(), date.day())),
    }
}

/// Epoch-aligned start timestamp of the `minutes`-minute bucket containing `ts`.
pub fn minute_bucket_start(ts: i64, minutes: u32) -> i64 {
    if minutes <= 1 {
        return ts;
    }
    let width = minutes as i64 * 60;
    ts.div_euclid(width) * width
}

/// Aggregate 1-minute bars into `minutes`-minute bars, bucketing by the bar `ts`
/// using epoch-aligned buckets, exactly as the pre-split store reader did.
/// Input must be sorted ascending by `ts`. `minutes<=1` returns a copy unchanged.
/// Prices use only positive-volume rows. An all-zero bucket is flat at its last
/// source close; original 1-minute rows remain unchanged.
pub fn aggregate_minute_bars(
    bars: &[crate::candle::Candle],
    minutes: u32,
) -> Vec<crate::candle::Candle> {
    if minutes <= 1 || bars.is_empty() {
        return bars.to_vec();
    }
    let mut out: Vec<crate::candle::Candle> = Vec::new();
    for c in bars {
        let bucket = minute_bucket_start(c.ts, minutes);
        match out.last_mut() {
            Some(b) if b.ts == bucket => {
                if c.volume > 0.0 {
                    if b.volume == 0.0 {
                        b.open = c.open;
                        b.high = c.high;
                        b.low = c.low;
                    } else {
                        b.high = b.high.max(c.high);
                        b.low = b.low.min(c.low);
                    }
                    b.close = c.close;
                } else if b.volume == 0.0 {
                    b.open = c.close;
                    b.high = c.close;
                    b.low = c.close;
                    b.close = c.close;
                }
                b.volume += c.volume;
            }
            _ => out.push(crate::candle::Candle {
                ts: bucket,
                open: if c.volume > 0.0 { c.open } else { c.close },
                high: if c.volume > 0.0 { c.high } else { c.close },
                low: if c.volume > 0.0 { c.low } else { c.close },
                close: c.close,
                volume: c.volume,
            }),
        }
    }
    out
}

/// Normalize a venue string to one of krx|nxt|unified (default krx).
pub fn normalize_venue(venue: &str) -> &'static str {
    match venue.trim().to_lowercase().as_str() {
        "nxt" | "nx" => "nxt",
        "unified" | "un" | "통합" => "unified",
        _ => "krx",
    }
}

/// 국장 종목 일봉 정산 시각의 하한(KST). 국장 거래는 20:00 에 끝나므로 어느 venue 도
/// 이보다 이르게 그날 봉을 굳히지 않는다 — 옛 설정 `CANDLE_UPDATE_AT(_KRX)=16:10` 이
/// 남아 있어도 이 시각으로 올려 쓴다(기동 때 [`warn_if_settle_configured_early`]).
pub const KR_DAILY_SETTLE_FLOOR: (u32, u32) = (20, 10);

/// 국장 지수(KOSPI·KOSDAQ·KOSPI200) D/W/M/Y 정산 시각(KST). 지수는 정규장(15:30)
/// 값이라 종목의 20:10 이 아니라 정규장 종료 + 40분인 이 시계로 굳는다. 게이트웨이
/// `market_index_freshness.go` 의 지수 기대 거래일도 같은 「정규장 종료 + 40분」이다.
pub const KR_INDEX_SETTLE_HHMM: (u32, u32) = (16, 10);

/// venue의 일봉 **정산 시각**(KST `(hh, mm)`). 그 시각이 지나야 그날 봉이 굳는다.
///
/// KRX 일봉(2026-10-22 사용자 결정): 가격은 정규장(15:30), 거래량은 그날 전체
/// 거래(시간외·애프터마켓 16:00~20:00 포함)다 — 그래서 KRX 도 그날 거래가 끝난 뒤
/// 20:10 에 굳고, 16:10~20:10 의 그날 봉은 형성 중이다. `unified`는 KRX/NXT 중 **늦은 쪽**이다 — 통합봉은 NXT
/// 애프터마켓(~20:00)까지 끝나야 그날 값이 더 이상 변하지 않는다. 설정값은
/// [`KR_DAILY_SETTLE_FLOOR`] 보다 이를 수 없다.
pub fn venue_settle_hhmm(venue: &str) -> (u32, u32) {
    let v = normalize_venue(venue);
    if v == "unified" {
        return std::cmp::max(venue_settle_hhmm("krx"), venue_settle_hhmm("nxt"));
    }
    configured_settle_hhmm(v).max(KR_DAILY_SETTLE_FLOOR)
}

fn configured_settle_hhmm(venue: &str) -> (u32, u32) {
    crate::backfill_util::parse_hhmm_or(&venue_update_time(venue), default_settle_hhmm(venue))
}

/// 기동 때 한 번: 하한보다 이른 설정값은 무시되고 하한을 쓴다는 것을 남긴다.
pub fn warn_if_settle_configured_early() {
    for venue in ["krx", "nxt"] {
        let configured = configured_settle_hhmm(venue);
        if configured < KR_DAILY_SETTLE_FLOOR {
            let (h, m) = KR_DAILY_SETTLE_FLOOR;
            tracing::warn!(
                "candle settle time for {venue} is configured as {:02}:{:02}, before the Korean \
                 trading day ends; using {h:02}:{m:02} instead",
                configured.0,
                configured.1
            );
        }
    }
}

/// 설정이 없을 때의 venue 별 일봉 정산 시각(KST). KRX·NXT 모두 애프터 종료
/// (20:00) 뒤다 — 형식이 잘못된 설정값도 이 시각으로 떨어진다.
fn default_settle_hhmm(venue: &str) -> (u32, u32) {
    match venue {
        "nxt" => (20, 30),
        _ => (20, 10),
    }
}

/// Per-venue daily update time (KST "HH:MM"). `CANDLE_UPDATE_AT_{VENUE}` wins;
/// otherwise krx falls back to `CANDLE_UPDATE_AT`, then the built-in default
/// (krx 20:10 after the KRX 애프터마켓 16:00~20:00, nxt 20:30 after the NXT
/// 애프터마켓 ~20:00).
pub fn venue_update_time(venue: &str) -> String {
    let v = normalize_venue(venue);
    let key = format!("CANDLE_UPDATE_AT_{}", v.to_uppercase());
    if let Some(t) = crate::util::env_non_empty(&key) {
        return t;
    }
    let (h, m) = default_settle_hhmm(v);
    let default = format!("{h:02}:{m:02}");
    match v {
        "nxt" => default,
        _ => crate::util::env_non_empty("CANDLE_UPDATE_AT").unwrap_or(default),
    }
}

/// `period`(D/W/M/Y) 버킷이 **확정되는 날**(그 버킷의 마지막 거래일).
///
/// 버킷 동일성 판정에도 그대로 쓴다 — 같은 버킷 ⟺ 같은 마지막 거래일이라,
/// 별도의 버킷 키 없이 이 한 함수로 "같은 버킷인가 / 그 버킷이 끝났는가"를 모두 답한다.
/// Legacy reader partition helper only; updater due decisions use N2.
pub fn bucket_final_trading_day(date: NaiveDate, period: &str) -> NaiveDate {
    match period.trim().to_ascii_uppercase().as_str() {
        // ISO 주(월~금)의 금요일.
        "W" => {
            let monday = date - Duration::days(date.weekday().num_days_from_monday() as i64);
            monday + Duration::days(4)
        }
        "M" => last_weekday_of_month(date),
        // 그 해 12월의 마지막 거래일.
        "Y" => NaiveDate::from_ymd_opt(date.year(), 12, 1)
            .map(last_weekday_of_month)
            .unwrap_or(date),
        // D는 그 날 자체가 버킷이다.
        _ => date,
    }
}

/// The last weekday (Mon–Fri) on/before the last calendar day of `date`'s month.
/// KRX/NXT trade Mon–Fri; weekends roll back to Friday. Holiday-agnostic — a period
/// bar is already finalized by its last calendar weekday, so fetching on that day
/// (even a holiday) returns the final W/M/Y bar.
pub(crate) fn last_weekday_of_month(date: NaiveDate) -> NaiveDate {
    let first_next = if date.month() == 12 {
        NaiveDate::from_ymd_opt(date.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1)
    }
    .unwrap();
    let mut last = first_next - Duration::days(1);
    while matches!(last.weekday(), Weekday::Sat | Weekday::Sun) {
        last -= Duration::days(1);
    }
    last
}
