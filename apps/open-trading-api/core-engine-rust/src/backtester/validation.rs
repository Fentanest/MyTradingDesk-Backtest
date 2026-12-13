//! Deterministic research validation derived from a completed backtest.
//!
//! The base engine owns fills/equity. This module never replays prices or
//! invents another PnL source; it partitions that exact curve and resamples the
//! exact realised trade sequence with an explicit seed.

use std::collections::BTreeMap;

use serde::Serialize;

use super::report::TradeInfo;

#[derive(Debug, Clone, Serialize)]
pub struct ValidationSummary {
    pub seed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rolling_oos: Option<RollingOosSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<BootstrapSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RollingOosSummary {
    pub folds: Vec<RollingOosFold>,
    pub fold_count: usize,
    pub aggregate_oos_return_pct: f64,
    pub boundary_timezone: String,
    /// This first implementation evaluates the submitted configuration. It is
    /// deliberately not labelled "in-sample best" until the grid runner owns
    /// candidate selection (ROAD-BT-7).
    pub selection_mode: String,
    // Compatibility summary of the complete expanding window.
    pub train_start: String,
    pub train_end: String,
    pub oos_start: String,
    pub oos_end: String,
    pub train_return_pct: f64,
    pub oos_return_pct: f64,
    pub boundary_basis: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct RollingOosFold {
    pub fold: usize,
    pub train_start: String,
    pub train_end: String,
    pub oos_start: String,
    pub oos_end: String,
    pub train_observations: usize,
    pub oos_observations: usize,
    pub train_return_pct: f64,
    pub oos_return_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BootstrapSummary {
    pub samples: u32,
    pub realised_trade_count: usize,
    pub median_profit: f64,
    pub p05_profit: f64,
    pub p95_profit: f64,
    pub p95_max_drawdown: f64,
    pub ruin_threshold: f64,
    pub ruin_probability_pct: f64,
    pub sampling_unit: &'static str,
}

fn pct(start: f64, end: f64) -> f64 {
    if !start.is_finite() || !end.is_finite() || start <= 0.0 {
        return 0.0;
    }
    ((end - start) / start) * 100.0
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

pub fn rolling_oos(
    curve: &BTreeMap<i64, f64>,
    oos_fraction: Option<f64>,
    boundary_timezone: &str,
    label: impl Fn(i64) -> String,
) -> Option<RollingOosSummary> {
    let fraction =
        oos_fraction.filter(|value| value.is_finite() && (0.05..=0.9).contains(value))?;
    let points = curve.iter().collect::<Vec<_>>();
    if points.len() < 4 {
        return None;
    }
    let oos_total = ((points.len() as f64) * fraction).ceil() as usize;
    let oos_total = oos_total.clamp(2, points.len() - 2);
    let initial_train = points.len() - oos_total;
    // Every OOS fold needs at least two observations to define a return.
    let fold_count = 3usize.min((oos_total / 2).max(1));
    let base_fold_size = oos_total / fold_count;
    let remainder = oos_total % fold_count;
    let mut cursor = initial_train;
    let mut folds = Vec::with_capacity(fold_count);
    let mut aggregate_oos_factor = 1.0_f64;
    for index in 0..fold_count {
        let width = base_fold_size + usize::from(index < remainder);
        let train = &points[..cursor];
        let oos = &points[cursor..cursor + width];
        // Carry the actual train-end equity into OOS so the first OOS step is
        // included rather than rebasing it away.
        let oos_return = pct(*points.get(cursor.saturating_sub(1))?.1, *oos.last()?.1);
        aggregate_oos_factor *= 1.0 + oos_return / 100.0;
        folds.push(RollingOosFold {
            fold: index + 1,
            train_start: label(*train.first()?.0),
            train_end: label(*train.last()?.0),
            oos_start: label(*oos.first()?.0),
            oos_end: label(*oos.last()?.0),
            train_observations: train.len(),
            oos_observations: oos.len(),
            train_return_pct: round4(pct(*train.first()?.1, *train.last()?.1)),
            oos_return_pct: round4(oos_return),
        });
        cursor += width;
    }
    let train = &points[..initial_train];
    let oos = &points[initial_train..];
    Some(RollingOosSummary {
        folds,
        fold_count,
        aggregate_oos_return_pct: round4((aggregate_oos_factor - 1.0) * 100.0),
        boundary_timezone: boundary_timezone.to_string(),
        selection_mode: "submitted_configuration_no_parameter_search".to_string(),
        train_start: label(*train.first()?.0),
        train_end: label(*train.last()?.0),
        oos_start: label(*oos.first()?.0),
        oos_end: label(*oos.last()?.0),
        train_return_pct: round4(pct(*train.first()?.1, *train.last()?.1)),
        // Compatibility summary uses the same carried boundary as the folds.
        oos_return_pct: round4(pct(
            *points.get(initial_train.saturating_sub(1))?.1,
            *oos.last()?.1,
        )),
        boundary_basis: "expanding train with non-overlapping ordered OOS observations",
    })
}

#[derive(Clone, Copy)]
struct XorShift64(u64);

impl XorShift64 {
    /// 시드 0 은 xorshift 의 고정점이라 쓸 수 없다. 1 과 겹치지 않는 비영 상수로
    /// 바꿔 seed 0 과 seed 1 이 서로 다른 수열을 만들게 한다(seed >= 1 은 그대로).
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

fn percentile(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

pub fn trade_order_bootstrap(
    trades: &[TradeInfo],
    initial_capital: f64,
    samples: u32,
    seed: u64,
    ruin_fraction: f64,
) -> Option<BootstrapSummary> {
    let profits = trades
        .iter()
        .filter_map(|trade| trade.profit)
        .filter(|profit| profit.is_finite())
        .collect::<Vec<_>>();
    if profits.is_empty() || samples == 0 || !initial_capital.is_finite() || initial_capital <= 0.0
    {
        return None;
    }
    let sample_count = samples.min(100_000);
    let ruin_fraction = if ruin_fraction.is_finite() {
        ruin_fraction.clamp(0.01, 0.99)
    } else {
        0.5
    };
    let ruin_threshold = initial_capital * ruin_fraction;
    let mut rng = XorShift64::new(seed);
    let mut terminal_profits = Vec::with_capacity(sample_count as usize);
    let mut max_drawdowns = Vec::with_capacity(sample_count as usize);
    let mut ruined = 0_u32;
    for _ in 0..sample_count {
        let mut equity = initial_capital;
        let mut peak = initial_capital;
        let mut max_drawdown = 0.0_f64;
        let mut hit_ruin = false;
        for _ in 0..profits.len() {
            let index = (rng.next() as usize) % profits.len();
            equity += profits[index];
            peak = peak.max(equity);
            if peak > 0.0 {
                max_drawdown = max_drawdown.max((peak - equity) / peak * 100.0);
            }
            hit_ruin |= equity <= ruin_threshold;
        }
        terminal_profits.push(equity - initial_capital);
        max_drawdowns.push(max_drawdown);
        ruined += u32::from(hit_ruin);
    }
    terminal_profits.sort_by(f64::total_cmp);
    max_drawdowns.sort_by(f64::total_cmp);
    Some(BootstrapSummary {
        samples: sample_count,
        realised_trade_count: profits.len(),
        median_profit: round4(percentile(&terminal_profits, 0.5)),
        p05_profit: round4(percentile(&terminal_profits, 0.05)),
        p95_profit: round4(percentile(&terminal_profits, 0.95)),
        p95_max_drawdown: round4(percentile(&max_drawdowns, 0.95)),
        ruin_threshold: round4(ruin_threshold),
        ruin_probability_pct: round4(ruined as f64 / sample_count as f64 * 100.0),
        sampling_unit: "realised trade order with replacement",
    })
}

pub fn build(
    curve: &BTreeMap<i64, f64>,
    trades: &[TradeInfo],
    initial_capital: f64,
    oos_fraction: Option<f64>,
    bootstrap_samples: u32,
    seed: u64,
    ruin_fraction: f64,
    boundary_timezone: &str,
    label: impl Fn(i64) -> String,
) -> Option<ValidationSummary> {
    let rolling_oos = rolling_oos(curve, oos_fraction, boundary_timezone, label);
    let bootstrap = trade_order_bootstrap(
        trades,
        initial_capital,
        bootstrap_samples,
        seed,
        ruin_fraction,
    );
    (rolling_oos.is_some() || bootstrap.is_some()).then_some(ValidationSummary {
        seed,
        rolling_oos,
        bootstrap,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xorshift_seed_zero_and_one_differ() {
        let (mut a, mut b) = (XorShift64::new(0), XorShift64::new(1));
        assert_ne!(a.next(), b.next());
    }

    fn sell(profit: f64) -> TradeInfo {
        TradeInfo {
            fee: 0.0,
            reason: "fixture".into(),
            symbol: "005930".to_string(),
            direction: "Sell".to_string(),
            quantity: 1,
            price: 1.0,
            time: "2026-01-01".to_string(),
            profit: Some(profit),
            profit_percent: None,
            entry_time: None,
            holding_bars: None,
            holding_days: None,
        }
    }

    #[test]
    fn split_stores_an_unambiguous_boundary() {
        let base = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let curve = (1..=10)
            .map(|day| (base + (day - 1) * 86_400, 100.0 + day as f64))
            .collect::<BTreeMap<_, _>>();
        let label = |ts: i64| chrono::DateTime::from_timestamp(ts, 0).unwrap().format("%Y-%m-%d").to_string();
        let split = rolling_oos(&curve, Some(0.3), "UTC-date", label).unwrap();
        assert_eq!(split.train_end, "2026-01-07");
        assert_eq!(split.oos_start, "2026-01-08");
        assert_eq!(split.fold_count, 1);
        assert_eq!(split.folds[0].oos_end, "2026-01-10");
    }

    #[test]
    fn bootstrap_is_seed_reproducible_and_bounded() {
        let trades = vec![sell(10.0), sell(-20.0), sell(30.0)];
        let left = trade_order_bootstrap(&trades, 100.0, 500, 42, 0.5).unwrap();
        let right = trade_order_bootstrap(&trades, 100.0, 500, 42, 0.5).unwrap();
        assert_eq!(left.p05_profit, right.p05_profit);
        assert_eq!(left.p95_max_drawdown, right.p95_max_drawdown);
        assert!((0.0..=100.0).contains(&left.ruin_probability_pct));
    }
}
