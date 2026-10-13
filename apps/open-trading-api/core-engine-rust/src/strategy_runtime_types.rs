//! 전략 평가·백테스트·워치봇이 공유하는 런타임 값.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Stock order side.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchBotProtection {
    #[serde(default = "default_protection_status")]
    pub protection_status: String,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub last_fresh_quote_at: Option<String>,
    /// Milliseconds since the last observed quote; null when no timestamp exists.
    #[serde(default)]
    pub quote_age: Option<i64>,
    #[serde(default)]
    pub reason: Option<String>,
}

fn default_protection_status() -> String {
    "degraded".into()
}

impl Default for WatchBotProtection {
    fn default() -> Self {
        Self {
            protection_status: default_protection_status(),
            since: None,
            last_fresh_quote_at: None,
            quote_age: None,
            reason: Some("quote_not_observed".into()),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WatchBotStockRuntime {
    #[serde(flatten)]
    pub protection: WatchBotProtection,
    pub code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub exchange: String,
    #[serde(default)]
    pub exchange_name: String,
    #[serde(default)]
    pub last_signal_action: Option<String>,
    #[serde(default)]
    pub last_signal_reason: Option<String>,
    #[serde(default)]
    pub last_signal_strength: Option<f64>,
    #[serde(default)]
    pub last_signal_at: Option<String>,
    #[serde(default)]
    pub last_price: Option<f64>,
    #[serde(default)]
    pub holding_qty: Option<u64>,
    #[serde(default)]
    pub holding_eval_amount: Option<u64>,
    #[serde(default)]
    pub holding_purchase_amount: Option<u64>,
    #[serde(default)]
    pub holding_ratio_pct: Option<f64>,
    #[serde(default)]
    pub holding_ratio_basis: Option<String>,
    #[serde(default)]
    pub pending_qty: Option<u64>,
    #[serde(default)]
    pub last_order_action: Option<String>,
    #[serde(default)]
    pub last_order_status: Option<String>,
    #[serde(default)]
    pub last_order_message: Option<String>,
    #[serde(default)]
    pub last_order_id: Option<String>,
    /// B2 — resting broker-resident protective stop order id (KIS ODNO) while a
    /// position is held with `use_broker_stop`. `None` = no broker stop outstanding.
    /// Cancel needs the org no too (KIS KRX_FWDG_ORD_ORGNO), kept alongside.
    #[serde(default)]
    pub broker_stop_order_no: Option<String>,
    #[serde(default)]
    pub broker_stop_org_no: Option<String>,
    #[serde(default)]
    pub last_order_at: Option<String>,
    #[serde(default)]
    pub last_attempt_at: Option<String>,
    #[serde(default)]
    pub last_processed_signal_key: Option<String>,
    #[serde(default)]
    pub strategy_qty: Option<u64>,
    #[serde(default)]
    pub strategy_avg_entry_price: Option<f64>,
    #[serde(default)]
    pub strategy_cost_amount: Option<u64>,
    #[serde(default)]
    pub strategy_market_value: Option<u64>,
    #[serde(default)]
    pub strategy_realized_pnl: Option<i64>,
    #[serde(default)]
    pub strategy_unrealized_pnl: Option<i64>,
    #[serde(default)]
    pub strategy_closed_trades: u64,
    #[serde(default)]
    pub strategy_winning_trades: u64,
    #[serde(default)]
    pub strategy_losing_trades: u64,
    #[serde(default)]
    pub curve_base_price: Option<u64>,
    #[serde(default)]
    pub strategy_peak_price: Option<f64>,
    #[serde(default)]
    pub strategy_trough_price: Option<f64>,
    #[serde(default)]
    pub trailing_active: bool,
    #[serde(default)]
    pub trailing_reference_price: Option<f64>,
    #[serde(default)]
    pub current_regime: Option<String>,
    #[serde(default)]
    pub current_regime_score: Option<f64>,
    #[serde(default)]
    pub regime_policy_active: Option<bool>,
    #[serde(default)]
    pub regime_policy_source: Option<String>,
    #[serde(default)]
    pub regime_policy_observed_at: Option<String>,
    #[serde(default)]
    pub long_horizon_status: Option<String>,
    #[serde(default)]
    pub long_horizon_evidence: Option<String>,
    #[serde(default)]
    pub regime_policy_observed_ts: Option<i64>,
    #[serde(default)]
    pub opening_range_high: Option<f64>,
    #[serde(default)]
    pub opening_range_low: Option<f64>,
    #[serde(default)]
    pub opening_range_mid: Option<f64>,
    #[serde(default)]
    pub opening_range_range_pct: Option<f64>,
    #[serde(default)]
    pub graph_state: BTreeMap<String, Value>,
}

