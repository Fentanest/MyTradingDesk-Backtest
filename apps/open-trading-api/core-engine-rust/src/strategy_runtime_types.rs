//! Shared runtime value types used by strategy evaluation, backtests and watch
//! bots. Repository-specific stock runtime rows stay in each engine.
use serde::{Deserialize, Serialize};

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
