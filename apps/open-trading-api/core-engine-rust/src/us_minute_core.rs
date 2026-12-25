//! Pure ET minute-grid and LS minute-relabel helpers shared byte-for-byte by
//! WTS and BT. Only session clock/classification; no runtime state or I/O.
use crate::us_session;
use chrono::Timelike;

/// 현재 칸의 시작 시각. 공급자(g3203) 분봉은 **ET 현지 자정을 기준으로 한 N분 격자**로 온다
/// (프런트 live/us.ts 도 120·240분을 ET 원문 격자로 받는다). epoch 기준으로 내림하면
/// 1~60분(60의 약수)은 ET 오프셋이 정시 단위라 같지만, 120·240분은 겨울(EST)에 한 시간
/// 어긋나 실제 현재 봉을 영영 못 찾는다(05:00 ET 120분 → 기대 05:00, 실제 04:00).
pub(crate) fn expected_minute_bucket(now: i64, minutes: u32) -> i64 {
    let step = i64::from(minutes.max(1));
    let local = us_session::local_naive_from_epoch(now);
    let minute_of_day = i64::from(local.time().hour() * 60 + local.time().minute());
    let start_minute = minute_of_day.div_euclid(step) * step;
    if matches!(minutes, 120 | 240) {
        // A native bucket can start on the other side of the DST transition.
        let midnight = local.date().and_hms_opt(0, 0, 0).unwrap();
        return us_session::local_naive_to_epoch(midnight + chrono::Duration::minutes(start_minute));
    }
    let into_bucket = (minute_of_day - start_minute) * 60 + i64::from(local.time().second());
    // 현지 시각을 다시 epoch 로 되돌리지 않고 실제 경과 시간만큼 빼 — 가을 전환의 두 번째 01:xx(EST)
    // 처럼 현지 시각이 모호한 구간에서도 값이 어긋나지 않는다.
    now - into_bucket
}

pub(crate) fn next_et_minute_bucket(ts: i64, minutes: u32) -> i64 {
    if minutes == 1 {
        // Preserve the next elapsed minute even in the repeated fall-back hour.
        return ts + 60;
    }
    let base = expected_minute_bucket(ts, minutes);
    let local = us_session::local_naive_from_epoch(base);
    let slot = (local.hour() * 60 + local.minute()) / minutes;
    let span = chrono::Duration::minutes(i64::from(minutes));
    let midnight = local.date().and_hms_opt(0, 0, 0).unwrap();
    let next_local = midnight + span * (slot + 1) as i32;
    let next = us_session::local_naive_to_epoch(next_local);
    // The spring gap maps nominal 02:00 to 01:00 EST. If that is the
    // blocked bucket itself, advance to the next wall-clock slot.
    if next <= ts {
        us_session::local_naive_to_epoch(next_local + span)
    } else {
        next
    }
}

pub(crate) fn chronological_minute_end(start: i64, minutes: u32) -> i64 {
    if 60 % minutes == 0 {
        start + i64::from(minutes) * 60
    } else {
        next_et_minute_bucket(start, minutes)
    }
}

pub(crate) fn is_us_chronological_minute_bar(start: i64, minutes: u32) -> bool {
    let end = chronological_minute_end(start, minutes);
    let first = us_session::at(start);
    let last = us_session::at(end - 1);
    let chronological = |code| matches!(code, us_session::PREMARKET | us_session::REGULAR | us_session::AFTER);
    chronological(first.code) && chronological(last.code) && first.trading_date == last.trading_date
}

pub(crate) fn relabel_minute_bars_to_interval_start(candles: &mut [crate::ls_rest::OverseasCandle], ncnt: u32) {
    if ncnt == 0 {
        return;
    }
    let span = ncnt as i64 * 60;
    for c in candles.iter_mut() {
        // 일봉 계열(시각 없음)과 파싱 실패분은 손대지 않는다 — 라벨 규약이 다르다.
        if c.ts <= 0 || c.local_time.is_empty() {
            continue;
        }
        let start = c.ts - span;
        // 문자열이 아니라 epoch 에서 되돌린다. 자정 넘김(00:00 → 전날 23:5x)과
        // DST 갭(03:00 EDT 의 1분 전은 02:59 가 아니라 01:59 EST)을 문자열 뺄셈으로
        // 하면 없는 벽시계를 만들어 낸다.
        let (local_date, local_time) = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(start);
        // 세션·거래일은 **시작 순간**으로 다시 판정한다. `from_local(원문)` 을 쓰면
        // 시작이 전날로 넘어가는 봉(라벨 00:00 → 시작 23:59)을 표현할 수 없다.
        let state = crate::us_session::at(start);
        c.ts = start;
        c.local_date = local_date;
        c.local_time = local_time;
        c.trading_date = state.trading_date;
        c.session = Some(state.code);
    }
}
