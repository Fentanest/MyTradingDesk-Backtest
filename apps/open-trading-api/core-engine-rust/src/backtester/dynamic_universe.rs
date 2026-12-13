//! BT #82-B dynamic (periodically re-screened) universe.
//!
//! Strictly point-in-time: the screen at rebalance time `t` reads only candles
//! with `ts <= t` and membership proven for the date of `t` (KR official /
//! lifecycle ledger, US by-id identity proof). Attributes that exist only as a
//! current catalog snapshot are rejected, never approximated.
use std::fmt;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{
    candle::Candle,
    screener::{self, MembershipFn, ScreenRequest},
};

/// Hard cap on the candidate pool: every candidate's candles are loaded and
/// simulated, so the pool bounds memory and run time.
pub const MAX_DYNAMIC_CANDIDATES: usize = 200;
/// Hard cap on how many symbols one rebalance may hold.
pub const MAX_DYNAMIC_TOP_N: usize = 50;

/// Numeric screener filters usable in a backtest. `industry_code` is a
/// current-catalog attribute: it is parsed only so it can be rejected loudly.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ScreenerFilters {
    pub min_price: Option<f64>,
    pub max_price: Option<f64>,
    pub adv_days: Option<usize>,
    pub min_adv: Option<f64>,
    pub max_adv: Option<f64>,
    pub return_days: Option<usize>,
    pub min_return_pct: Option<f64>,
    pub max_return_pct: Option<f64>,
    pub volatility_days: Option<usize>,
    pub min_volatility_pct: Option<f64>,
    pub max_volatility_pct: Option<f64>,
    pub rsi_days: Option<usize>,
    pub min_rsi: Option<f64>,
    pub max_rsi: Option<f64>,
    pub above_ma_days: Option<usize>,
    pub below_ma_days: Option<usize>,
    pub industry_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DynamicUniverseConfig {
    /// monthly | weekly | every_n_bars
    pub rebalance_schedule: String,
    #[serde(default)]
    pub every_n_bars: Option<usize>,
    pub top_n: usize,
    /// Omitted = period-overlapping historical ledger pool (capped at MAX_DYNAMIC_CANDIDATES).
    #[serde(default)]
    pub candidate_symbols: Option<Vec<String>>,
    pub market: String,
    #[serde(default)]
    pub filters: ScreenerFilters,
    /// close | adv | return_pct | volatility_pct | rsi
    pub rank_by: String,
    /// desc (default) | asc
    #[serde(default)]
    pub rank_order: Option<String>,
}

impl DynamicUniverseConfig {
    pub fn validate(&self, request_market: &str) -> Result<(), String> {
        if !self.market.eq_ignore_ascii_case(request_market) {
            return Err("DYNAMIC_UNIVERSE_MARKET_MISMATCH: dynamic_universe.market must equal the request market".into());
        }
        match (self.rebalance_schedule.as_str(), self.every_n_bars) {
            ("monthly" | "weekly", None) => {}
            ("monthly" | "weekly", Some(_)) => return Err("every_n_bars is only valid with rebalance_schedule=every_n_bars".into()),
            ("every_n_bars", Some(n)) if n >= 1 => {}
            ("every_n_bars", _) => return Err("rebalance_schedule=every_n_bars requires every_n_bars >= 1".into()),
            _ => return Err("rebalance_schedule must be monthly, weekly or every_n_bars".into()),
        }
        if self.top_n == 0 || self.top_n > MAX_DYNAMIC_TOP_N {
            return Err(format!("DYNAMIC_UNIVERSE_TOP_N_LIMIT: top_n must be within 1..={MAX_DYNAMIC_TOP_N}"));
        }
        if self.filters.industry_code.is_some() {
            return Err("PIT_UNSUPPORTED_FILTER: industry_code is a current-catalog attribute and cannot be used in a point-in-time backtest".into());
        }
        if let Some(symbols) = &self.candidate_symbols {
            if symbols.is_empty() {
                return Err("candidate_symbols must not be empty when given".into());
            }
            if symbols.len() > MAX_DYNAMIC_CANDIDATES {
                return Err(format!("DYNAMIC_UNIVERSE_CANDIDATE_LIMIT: at most {MAX_DYNAMIC_CANDIDATES} candidate symbols (got {})", symbols.len()));
            }
            let mut seen = std::collections::BTreeSet::new();
            for symbol in symbols {
                let key = symbol.trim();
                if key.is_empty() || !seen.insert(key.to_ascii_uppercase()) {
                    return Err("candidate_symbols must be non-empty and unique".into());
                }
            }
        }
        screener::validate_filters(&self.screen_request()).map_err(|e| e.1)?;
        Ok(())
    }

    /// The static screener request equivalent to this config (rank included).
    pub(crate) fn screen_request(&self) -> ScreenRequest {
        let f = &self.filters;
        ScreenRequest {
            mode: "pit".into(),
            market: self.market.to_ascii_lowercase(),
            as_of: None,
            preset: None,
            exchange: None,
            min_price: f.min_price,
            max_price: f.max_price,
            adv_days: f.adv_days,
            min_adv: f.min_adv,
            max_adv: f.max_adv,
            return_days: f.return_days,
            min_return_pct: f.min_return_pct,
            max_return_pct: f.max_return_pct,
            volatility_days: f.volatility_days,
            min_volatility_pct: f.min_volatility_pct,
            max_volatility_pct: f.max_volatility_pct,
            rsi_days: f.rsi_days,
            min_rsi: f.min_rsi,
            max_rsi: f.max_rsi,
            above_ma_days: f.above_ma_days,
            below_ma_days: f.below_ma_days,
            rank_by: Some(self.rank_by.clone()),
            rank_order: self.rank_order.clone(),
            limit: None,
            industry_code: None,
        }
    }
}

/// Provenance and survivorship caveats recorded in `BacktestAssumptions` for a
/// dynamic-universe run so users can tell whether candidates came from a
/// historical ledger or a manually selected subset, and whether any US
/// candidates lacked proven `valid_from`/`valid_to` bounds.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DynamicUniverseProvenance {
    /// "user_selected" | "kr_official_and_lifecycle_ledger" | "us_identity_map"
    pub candidate_pool_source: String,
    /// "kr_official_and_lifecycle_ledger" | "us_identity_map_coords"
    pub membership_basis: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub us_provisional_candidate_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub survivorship_note: Option<String>,
}

/// Membership proof carried by the run request (not serialised).
#[derive(Clone)]
pub struct MembershipHandle {
    pub check: MembershipFn,
    pub provenance: Option<DynamicUniverseProvenance>,
}

impl MembershipHandle {
    pub fn with_provenance(check: MembershipFn, provenance: DynamicUniverseProvenance) -> Self {
        Self { check, provenance: Some(provenance) }
    }

    #[cfg(test)]
    pub fn test_only(check: MembershipFn) -> Self {
        Self { check, provenance: None }
    }
}

impl fmt::Debug for MembershipHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MembershipHandle")
            .field("provenance", &self.provenance)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RebalanceEvent {
    pub date: String,
    pub ts: i64,
    /// Ranked selection after this rebalance.
    pub selected: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub kept: Vec<String>,
    /// Candidates that passed every filter before the `top_n` cut.
    pub matched: usize,
}

fn iso_week(day: NaiveDate) -> (i32, u32) {
    let week = day.iso_week();
    (week.year(), week.week())
}

fn day_of(ts: i64) -> Option<NaiveDate> {
    chrono::DateTime::from_timestamp(ts, 0).map(|t| t.date_naive())
}

/// Whether `ts` (the `step_index`-th bar of the run) starts a new rebalance
/// period. The first bar always selects the initial universe.
pub(super) fn is_rebalance_bar(cfg: &DynamicUniverseConfig, step_index: usize, ts: i64, prev_ts: Option<i64>) -> bool {
    let Some(prev) = prev_ts else { return true };
    match cfg.rebalance_schedule.as_str() {
        "every_n_bars" => step_index % cfg.every_n_bars.unwrap_or(1).max(1) == 0,
        schedule => {
            let (Some(now), Some(before)) = (day_of(ts), day_of(prev)) else { return false };
            if schedule == "monthly" {
                (now.year(), now.month()) != (before.year(), before.month())
            } else {
                iso_week(now) != iso_week(before)
            }
        }
    }
}

/// Point-in-time selection at `ts`: candles are cut at `ts`, membership is
/// proven for the date of `ts`, then the static screener's metrics, filters and
/// ranking decide. Returns the ranked top-`top_n` and the pre-cut match count.
pub(super) fn select_universe(
    cfg: &DynamicUniverseConfig,
    screen: &ScreenRequest,
    pool: &[(&str, &[Candle])],
    member: &MembershipFn,
    ts: i64,
) -> (Vec<String>, usize) {
    let Some(day) = day_of(ts) else { return (Vec::new(), 0) };
    let mut rows: Vec<(&str, screener::Metrics)> = Vec::new();
    for (symbol, candles) in pool {
        let end = candles.partition_point(|c| c.ts <= ts);
        let Some(last) = end.checked_sub(1).map(|i| &candles[i]) else { continue };
        if !member(symbol, day) {
            continue;
        }
        if day_of(last.ts).is_none_or(|d| (day - d).num_days() > screener::STALE_DAYS) {
            continue;
        }
        if let Some(m) = screener::metrics(&candles[..end], screen) {
            if screener::passes(&m, screen) {
                rows.push((symbol, m));
            }
        }
    }
    let by = cfg.rank_by.as_str();
    let desc = cfg.rank_order.as_deref() != Some("asc");
    rows.retain(|(_, m)| m.rank_value(by).is_some());
    rows.sort_by(|a, b| {
        let (x, y) = (a.1.rank_value(by).unwrap_or(0.0), b.1.rank_value(by).unwrap_or(0.0));
        let ord = x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal);
        (if desc { ord.reverse() } else { ord }).then_with(|| a.0.cmp(b.0))
    });
    let matched = rows.len();
    rows.truncate(cfg.top_n);
    (rows.into_iter().map(|(s, _)| s.to_string()).collect(), matched)
}
