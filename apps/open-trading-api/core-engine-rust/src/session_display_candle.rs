//! N15-F display transport only. No Candle/Row, storage API, Deref, AsRef or
//! conversion to a persistable slice belongs in this module. F producers and
//! cache restoration must keep this envelope, including provider_unsettled.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayPeriod {
    D,
    W,
    M,
    Y,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayIdentity {
    pub schema: u32,
    pub symbol: String,
    pub period: DisplayPeriod,
    pub trading_date: String,
    pub session_code: String,
    pub session_start_ts: i64,
    pub authority_generation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayBarKind {
    ProviderUnsettled,
    OwnFeedAggregate,
    QuoteSeed,
    AfterExtendedRegular,
}

/// Deliberately uses display `time`, not the storage Candle's `ts`. The UTC
/// midnight date label is distinct from the absolute session window timestamps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayOhlcv {
    pub time: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionDisplayCandle {
    pub identity: DisplayIdentity,
    pub forming_bar: Option<DisplayOhlcv>,
    pub bar_kind: DisplayBarKind,
    pub state: String,
    pub reason: Option<String>,
    pub price_basis: String,
    pub window_start: i64,
    pub window_end: i64,
    pub observed_one_minute_count: u64,
    pub verified_no_trade_count: u64,
    pub required_prefix_count: u64,
    pub evidence_generation: String,
    pub data_as_of: Option<i64>,
    pub observed_at: i64,
    pub valid_until: i64,
    pub retry_at: Option<i64>,
}

// ---------------------------------------------------------------------------
// 라벨 규약 마커
// ---------------------------------------------------------------------------

/// 이 주기의 봉 `ts` 가 **무엇을 가리키는가.** 마커 파일과 차트 응답
/// (`ls_overseas_chart::render` 의 `bar_labeling`)이 **같은 함수**를 쓴다 — 규약을
/// 두 곳에서 따로 주장하면 그중 하나는 반드시 거짓이 된다.
///
/// # 왜 하나가 아닌가 (종전 고지가 거짓이었던 지점)
/// 종전에는 `crate::us_session::BAR_LABELING`(= `interval_start`) 하나를 스토어 전체와
/// 모든 응답에 붙였다. 그 상수의 정의부는 **분봉 한정**인데(us_session.rs 문서
/// "이 경로가 내보내는 분봉의…") 사용부가 스코프를 벗겨 버린 것이다. 실측은 이렇다:
/// `us/W/AAPL.csv` 첫 ts 1294358400 = 2011-01-07(금, 그 주의 **마지막** 거래일),
/// `us/M/` 1296432000 = 2011-01-31(1월 **말일**), `us/Y/` 1325203200 = 2011-12-30.
/// `interval_start` 라면 각각 2011-01-03 / 01-01 / 01-01 이어야 한다.
///
/// 값 자체를 바꾸는 것(W/M/Y 를 구간 시작으로 재라벨)은 스토어 전량 마이그레이션이라
/// 하지 않는다 — **고지를 사실에 맞춘다.** 마커 파일의 존재 이유가 "다음 사람이
/// 규약을 추측하지 않게"이므로, 거짓 고지는 마커가 없는 것보다 나쁘다.
pub fn bar_labeling_for(period: &str) -> &'static str {
    if crate::candle_time::minute_ncnt(period).is_some() {
        // 분봉만 진짜 `interval_start` 다 — 보정 지점은 `finish_minute` 한 곳이다.
        crate::us_session::BAR_LABELING
    } else if period.trim().eq_ignore_ascii_case("D") {
        // 그 거래일의 UTC 자정. "구간 시작"(직전 ET 20:00)이 아니라 날짜 스탬프다.
        "utc_midnight_of_local_trading_date"
    } else {
        // W/M/Y — LS g3204 가 버킷의 마지막 거래일로 스탬프한다(위 실측).
        "bucket_last_trading_day"
    }
}

/// [`bar_labeling_for`] 를 화면이 그대로 고지할 수 있는 한 문장.
pub fn bar_labeling_note_for(period: &str) -> &'static str {
    if crate::candle_time::minute_ncnt(period).is_some() {
        crate::us_session::BAR_LABELING_NOTE
    } else if period.trim().eq_ignore_ascii_case("D") {
        "일봉 ts 는 그 **거래일(ET)** 의 UTC 자정이다 — 절대 구간 시작이 아니다\
         (거래일은 전날 ET 20:00 에 열린다). 되돌림 보정을 하면 안 된다."
    } else {
        "주/월/년봉 ts 는 그 버킷의 **마지막 거래일**(진행 중이면 그 시점까지의 마지막 \
         거래일)이다. 구간 시작이 아니므로 한 주기 되돌리면 안 된다."
    }
}
