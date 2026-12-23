//! Small shared helpers.
//!
//! KST "today" date — consolidated from byte-identical per-module copies
//! (removed PostgreSQL candle-cache helper, main::ls_kst_today,
//! investor_flow_store::today_kst, candle_store::today_kst). KST is a fixed
//! +09:00 offset (no DST), so `Utc::now().with_timezone(+09:00).date_naive()`
//! and `(Utc::now() + 9h).date_naive()` are equivalent for every instant.
//! (UTC를 그대로 쓰면 KST 자정~09시 사이에 전일로 밀려 당일 데이터가 빠진다.)
//!
//! `kst_offset`은 이 고정 KST 존 생성만 맡는다. 미장 ET는 IANA
//! `America/New_York`와 DST가 필요한 별도 계약(`crate::us_session`)이므로 이
//! 헬퍼에 존 이름이나 임의 오프셋을 받게 합치지 않는다.

use chrono::{Duration, FixedOffset, NaiveDate, Utc};

/// KST fixed offset (+09:00) in seconds.
pub const KST_OFFSET_SECS: i64 = 9 * 3600;

/// KST fixed offset (+09:00).
pub fn kst_offset() -> FixedOffset {
    FixedOffset::east_opt(KST_OFFSET_SECS as i32).expect("KST fixed offset must be valid")
}

/// Today's calendar date in KST (fixed +09:00).
pub fn today_kst_date() -> NaiveDate {
    let kst = kst_offset();
    Utc::now().with_timezone(&kst).date_naive()
}

/// 지금(KST, 고정 +09:00)의 벽시계 시각. 날짜뿐 아니라 **시각**으로 판정해야 하는
/// 곳(정산 시각 경과 여부, 세션 창 안인가)이 같은 한 지점을 쓰게 한다.
#[cfg(test)]
pub fn now_kst_naive() -> chrono::NaiveDateTime {
    let kst = kst_offset();
    Utc::now().with_timezone(&kst).naive_local()
}

/// Today's KST date formatted as `YYYYMMDD`.
pub fn today_kst_yyyymmdd() -> String {
    today_kst_date().format("%Y%m%d").to_string()
}

/// Wall-clock wait until the next KST `hh:mm:00` (today if still ahead,
/// otherwise tomorrow). Falls back to 1h when the interval doesn't convert.
/// Consolidated from the byte-identical scheduler blocks in
/// candle_store::spawn_daily_updater / investor_flow_store::spawn_daily_updater.
/// `hh`/`mm` must be a valid time of day (guaranteed by the callers' parse_hhmm).
pub fn wait_until_next_kst_hhmm(hh: u32, mm: u32) -> std::time::Duration {
    let kst = kst_offset();
    let now = Utc::now().with_timezone(&kst);
    let mut next = now
        .date_naive()
        .and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(kst)
        .unwrap();
    if next <= now {
        next += Duration::days(1);
    }
    (next - now)
        .to_std()
        .unwrap_or(std::time::Duration::from_secs(3600))
}
