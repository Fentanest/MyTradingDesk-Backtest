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
