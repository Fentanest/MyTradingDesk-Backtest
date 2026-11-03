use std::collections::BTreeMap;

use serde::Serialize;

use super::{CandleInterval, RunRequest};

#[derive(Debug, Clone, Serialize)]
pub struct PerformanceMetrics {
    pub basic: BasicMetrics,
    pub risk: RiskMetrics,
    pub greeks: GreeksMetrics,
    pub volatility: VolatilityMetrics,
    pub benchmark: BenchmarkMetrics,
    pub trading: TradingMetrics,
    pub other: OtherMetrics,
}

#[derive(Debug, Clone, Serialize)]
pub struct BasicMetrics {
    pub total_return: f64,
    pub annual_return: f64,
    pub max_drawdown: f64,
    pub start_equity: f64,
    pub end_equity: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RiskMetrics {
    pub sharpe_ratio: f64,
    pub sortino_ratio: f64,
    pub calmar_ratio: f64,
    pub probabilistic_sharpe: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct GreeksMetrics {
    pub alpha: f64,
    pub beta: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct VolatilityMetrics {
    pub annual_std_dev: f64,
    pub annual_variance: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BenchmarkMetrics {
    pub information_ratio: f64,
    pub tracking_error: f64,
    pub treynor_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TradingMetrics {
    pub total_orders: i64,
    pub win_rate: f64,
    pub loss_rate: f64,
    pub avg_win: f64,
    pub avg_loss: f64,
    pub profit_loss_ratio: f64,
    pub profit_factor: f64,
    pub expectancy: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OtherMetrics {
    pub total_fees: f64,
    pub portfolio_turnover: f64,
    pub estimated_capacity: f64,
    pub drawdown_recovery: f64,
}

pub(crate) fn build_performance_metrics(
    req: &RunRequest,
    equity_curve: &BTreeMap<String, f64>,
    benchmark_curve: Option<&BTreeMap<String, f64>>,
    realized_profits: &[f64],
    realized_profit_percents: &[f64],
    total_fees: f64,
    total_turnover: f64,
    total_orders: usize,
) -> PerformanceMetrics {
    let daily_values: Vec<f64> = equity_curve.values().copied().collect();
    let periods_per_year = req
        .candle_interval()
        .map(|interval| interval.periods_per_year())
        .unwrap_or(252.0);
    let final_capital = daily_values.last().copied().unwrap_or(req.initial_capital);
    let net_profit_percent = percent_change(req.initial_capital, final_capital);
    let daily_returns = daily_return_series(&daily_values);
    let sharpe = sharpe_ratio(&daily_returns, periods_per_year);
    let sortino = sortino_ratio(&daily_returns, periods_per_year);
    let max_drawdown = max_drawdown(&daily_values);
    let annual_return = annualized_return(
        req.initial_capital,
        final_capital,
        daily_values.len(),
        periods_per_year,
    );
    let calmar_ratio = if max_drawdown > f64::EPSILON {
        annual_return / max_drawdown
    } else {
        0.0
    };
    let wins: Vec<f64> = realized_profits
        .iter()
        .copied()
        .filter(|value| *value > 0.0)
        .collect();
    let losses: Vec<f64> = realized_profits
        .iter()
        .copied()
        .filter(|value| *value < 0.0)
        .collect();
    let wins_pct: Vec<f64> = realized_profit_percents
        .iter()
        .copied()
        .filter(|value| *value > 0.0)
        .collect();
    let losses_pct: Vec<f64> = realized_profit_percents
        .iter()
        .copied()
        .filter(|value| *value < 0.0)
        .collect();
    let avg_win = average(&wins_pct);
    let avg_loss = average(&losses_pct);
    // 손실 거래가 하나도 없으면 profit factor 는 정의상 무한대다. 종전에는
    // **총이익 금액**을 그대로 뱉어서 3,483,168 같은 값이 "비율" 자리에 찍혔다.
    // 비교 화면에서 다른 엔진의 2.7 옆에 놓이면 오독을 부른다.
    let profit_factor = if losses.is_empty() {
        if wins.is_empty() {
            0.0
        } else {
            f64::INFINITY
        }
    } else {
        wins.iter().sum::<f64>()
            / losses
                .iter()
                .map(|value| value.abs())
                .sum::<f64>()
                .max(f64::EPSILON)
    };
    let win_rate = percentage(wins.len(), realized_profits.len());
    let loss_rate = percentage(losses.len(), realized_profits.len());
    let profit_loss_ratio = if avg_loss.abs() > f64::EPSILON {
        avg_win / avg_loss.abs()
    } else {
        0.0
    };
    let expectancy = if realized_profit_percents.is_empty() {
        0.0
    } else {
        realized_profit_percents.iter().sum::<f64>() / realized_profit_percents.len() as f64
    };
    let probabilistic_sharpe = probabilistic_sharpe_ratio(&daily_returns, sharpe / periods_per_year.sqrt());
    let benchmark_stats = benchmark_statistics(
        equity_curve,
        benchmark_curve,
        req.initial_capital,
        periods_per_year,
    );

    PerformanceMetrics {
        basic: BasicMetrics {
            total_return: round2(net_profit_percent),
            annual_return: round2(annual_return),
            max_drawdown: round2(max_drawdown),
            start_equity: round2(req.initial_capital),
            end_equity: round2(final_capital),
        },
        risk: RiskMetrics {
            sharpe_ratio: round4(sharpe),
            sortino_ratio: round4(sortino),
            calmar_ratio: round4(calmar_ratio),
            probabilistic_sharpe: round2(probabilistic_sharpe),
        },
        greeks: GreeksMetrics {
            alpha: round4(benchmark_stats.alpha),
            beta: round4(benchmark_stats.beta),
        },
        volatility: VolatilityMetrics {
            // 비율(0.271 = 27.1%)로 통일한다. 종전에는 여기만 ×100 을 해서
            // 퍼센트로 나갔고, 같은 값이 LEAN 0.271 / Rust 32.79 로 보였다.
            annual_std_dev: round4(stddev(&daily_returns) * periods_per_year.sqrt()),
            annual_variance: round4(variance(&daily_returns) * periods_per_year),
        },
        benchmark: BenchmarkMetrics {
            information_ratio: round4(benchmark_stats.information_ratio),
            tracking_error: round4(benchmark_stats.tracking_error),
            treynor_ratio: round4(benchmark_stats.treynor_ratio),
        },
        trading: TradingMetrics {
            total_orders: total_orders as i64,
            win_rate: round2(win_rate),
            loss_rate: round2(loss_rate),
            avg_win: round2(avg_win),
            avg_loss: round2(avg_loss),
            profit_loss_ratio: round4(profit_loss_ratio),
            profit_factor: round4(profit_factor),
            expectancy: round2(expectancy),
        },
        other: OtherMetrics {
            total_fees: round2(total_fees),
            portfolio_turnover: round2(if req.initial_capital > 0.0 {
                (total_turnover / req.initial_capital) * 100.0
            } else {
                0.0
            }),
            estimated_capacity: 0.0,
            drawdown_recovery: drawdown_recovery_periods(&daily_values),
        },
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BenchmarkDerived {
    alpha: f64,
    beta: f64,
    information_ratio: f64,
    tracking_error: f64,
    treynor_ratio: f64,
}

pub(crate) fn candle_time_key_for_market(ts: i64, interval: CandleInterval, is_us: bool) -> String {
    if interval.is_intraday() && is_us {
        return crate::us_session::local_naive_from_epoch(ts)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| {
            if interval.is_intraday() {
                dt.format("%Y-%m-%dT%H:%M:%S").to_string()
            } else {
                dt.date_naive().format("%Y-%m-%d").to_string()
            }
        })
        .unwrap_or_else(|| "1970-01-01".to_string())
}

pub(crate) fn trade_time_string_for_market(
    ts: i64,
    interval: CandleInterval,
    is_us: bool,
) -> String {
    candle_time_key_for_market(ts, interval, is_us)
}

pub(crate) fn percent_change(base: f64, current: f64) -> f64 {
    if base.abs() <= f64::EPSILON {
        0.0
    } else {
        ((current - base) / base) * 100.0
    }
}

fn daily_return_series(values: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    for pair in values.windows(2) {
        let prev = pair[0];
        let current = pair[1];
        if prev.abs() <= f64::EPSILON {
            continue;
        }
        out.push((current / prev) - 1.0);
    }
    out
}

fn annualized_return(
    initial: f64,
    final_capital: f64,
    periods: usize,
    periods_per_year: f64,
) -> f64 {
    if periods <= 1 || initial <= 0.0 || final_capital <= 0.0 {
        return percent_change(initial, final_capital);
    }
    let years = periods as f64 / periods_per_year.max(1.0);
    if years <= 0.0 {
        return 0.0;
    }
    ((final_capital / initial).powf(1.0 / years) - 1.0) * 100.0
}

fn max_drawdown(values: &[f64]) -> f64 {
    let mut peak = f64::MIN;
    let mut max_dd = 0.0;
    for &value in values {
        peak = peak.max(value);
        if peak > 0.0 {
            let dd = ((value - peak) / peak) * 100.0;
            if dd < max_dd {
                max_dd = dd;
            }
        }
    }
    max_dd.abs()
}

fn drawdown_recovery_periods(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }

    let mut peak = values[0];
    let mut recovery_target = 0.0;
    let mut trough_index = None;
    let mut max_drawdown = 0.0;

    for (index, value) in values.iter().copied().enumerate() {
        if value > peak {
            peak = value;
        }
        if peak <= f64::EPSILON {
            continue;
        }
        let drawdown = (value - peak) / peak;
        if drawdown < max_drawdown {
            max_drawdown = drawdown;
            recovery_target = peak;
            trough_index = Some(index);
        }
    }

    let Some(start_index) = trough_index else {
        return 0.0;
    };

    for (offset, value) in values.iter().copied().enumerate().skip(start_index) {
        if value >= recovery_target {
            return (offset - start_index) as f64;
        }
    }

    0.0
}

fn sharpe_ratio(returns: &[f64], periods_per_year: f64) -> f64 {
    let std = stddev(returns);
    if std <= f64::EPSILON {
        return 0.0;
    }
    average(returns) / std * periods_per_year.max(1.0).sqrt()
}

fn sortino_ratio(returns: &[f64], periods_per_year: f64) -> f64 {
    let downside: Vec<f64> = returns
        .iter()
        .copied()
        .filter(|value| *value < 0.0)
        .collect();
    let downside_std = stddev(&downside);
    if downside_std <= f64::EPSILON {
        return 0.0;
    }
    average(returns) / downside_std * periods_per_year.max(1.0).sqrt()
}

fn percentage(part: usize, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    (part as f64 / total as f64) * 100.0
}

fn average(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

fn variance(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let mean = average(values);
    values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f64>()
        / values.len() as f64
}

fn stddev(values: &[f64]) -> f64 {
    variance(values).sqrt()
}

fn benchmark_statistics(
    equity_curve: &BTreeMap<String, f64>,
    benchmark_curve: Option<&BTreeMap<String, f64>>,
    initial_capital: f64,
    periods_per_year: f64,
) -> BenchmarkDerived {
    let Some(benchmark_curve) = benchmark_curve else {
        return BenchmarkDerived::default();
    };

    let aligned = aligned_return_series(equity_curve, benchmark_curve, initial_capital);
    let Some((strategy_returns, benchmark_returns)) = aligned else {
        return BenchmarkDerived::default();
    };
    if strategy_returns.len() < 2 || strategy_returns.len() != benchmark_returns.len() {
        return BenchmarkDerived::default();
    }

    let benchmark_variance = variance(&benchmark_returns);
    let beta = if benchmark_variance > f64::EPSILON {
        covariance(&strategy_returns, &benchmark_returns) / benchmark_variance
    } else {
        0.0
    };
    let active_returns: Vec<f64> = strategy_returns
        .iter()
        .zip(benchmark_returns.iter())
        .map(|(strategy, benchmark)| strategy - benchmark)
        .collect();
    let tracking_error = stddev(&active_returns) * periods_per_year.sqrt() * 100.0;
    let information_ratio = if stddev(&active_returns) > f64::EPSILON {
        average(&active_returns) / stddev(&active_returns) * periods_per_year.sqrt()
    } else {
        0.0
    };
    let treynor_ratio = if beta.abs() > f64::EPSILON {
        average(&strategy_returns) * periods_per_year / beta
    } else {
        0.0
    };
    let alpha =
        (average(&strategy_returns) - beta * average(&benchmark_returns)) * periods_per_year;

    BenchmarkDerived {
        alpha,
        beta,
        information_ratio,
        tracking_error,
        treynor_ratio,
    }
}

fn aligned_return_series(
    equity_curve: &BTreeMap<String, f64>,
    benchmark_curve: &BTreeMap<String, f64>,
    initial_capital: f64,
) -> Option<(Vec<f64>, Vec<f64>)> {
    let strategy_values: Vec<f64> = equity_curve
        .iter()
        .filter_map(|(date, value)| {
            benchmark_curve
                .get(date)
                .map(|benchmark_pct| (*value, initial_capital * (1.0 + (benchmark_pct / 100.0))))
        })
        .map(|(value, _)| value)
        .collect();
    let benchmark_values: Vec<f64> = equity_curve
        .iter()
        .filter_map(|(date, _)| {
            benchmark_curve
                .get(date)
                .map(|benchmark_pct| initial_capital * (1.0 + (benchmark_pct / 100.0)))
        })
        .collect();

    if strategy_values.len() < 2 || strategy_values.len() != benchmark_values.len() {
        return None;
    }

    Some((
        daily_return_series(&strategy_values),
        daily_return_series(&benchmark_values),
    ))
}

fn covariance(lhs: &[f64], rhs: &[f64]) -> f64 {
    if lhs.len() < 2 || lhs.len() != rhs.len() {
        return 0.0;
    }
    let lhs_mean = average(lhs);
    let rhs_mean = average(rhs);
    lhs.iter()
        .zip(rhs.iter())
        .map(|(left, right)| (left - lhs_mean) * (right - rhs_mean))
        .sum::<f64>()
        / lhs.len() as f64
}

fn probabilistic_sharpe_ratio(returns: &[f64], sharpe: f64) -> f64 {
    if returns.len() < 2 {
        return 0.0;
    }

    let skewness = skewness(returns);
    let kurtosis = kurtosis(returns);
    let samples = returns.len() as f64;
    let denominator = 1.0 - skewness * sharpe + ((kurtosis - 1.0) / 4.0) * sharpe.powi(2);
    if denominator <= f64::EPSILON {
        return 0.0;
    }

    let z_score = sharpe * (samples - 1.0).sqrt() / denominator.sqrt();
    normal_cdf(z_score) * 100.0
}

#[test]
fn probabilistic_sharpe_uses_per_period_ratio() {
    // Four returns: mean 1%, std 1%, skew 0, kurtosis 1. z = sqrt(3).
    let req = RunRequest { initial_capital: 100.0, interval: "1d".into(), ..Default::default() };
    let curve = BTreeMap::from([
        ("1".into(),100.0), ("2".into(),100.0), ("3".into(),102.0),
        ("4".into(),102.0), ("5".into(),104.04),
    ]);
    let metrics = build_performance_metrics(&req, &curve, None, &[], &[], 0.0, 0.0, 0);
    assert!((metrics.risk.probabilistic_sharpe - 95.84).abs() < 0.02);
}

fn skewness(values: &[f64]) -> f64 {
    if values.len() < 3 {
        return 0.0;
    }
    let mean = average(values);
    let std = stddev(values);
    if std <= f64::EPSILON {
        return 0.0;
    }
    values
        .iter()
        .map(|value| ((value - mean) / std).powi(3))
        .sum::<f64>()
        / values.len() as f64
}

fn kurtosis(values: &[f64]) -> f64 {
    if values.len() < 4 {
        return 3.0;
    }
    let mean = average(values);
    let std = stddev(values);
    if std <= f64::EPSILON {
        return 3.0;
    }
    values
        .iter()
        .map(|value| ((value - mean) / std).powi(4))
        .sum::<f64>()
        / values.len() as f64
}

fn normal_cdf(z: f64) -> f64 {
    0.5 * (1.0 + erf(z / 2.0_f64.sqrt()))
}

fn erf(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let a1 = 0.254_829_592;
    let a2 = -0.284_496_736;
    let a3 = 1.421_413_741;
    let a4 = -1.453_152_027;
    let a5 = 1.061_405_429;
    let p = 0.327_591_1;

    let t = 1.0 / (1.0 + p * x);
    let y = 1.0 - (((((a5 * t + a4) * t + a3) * t + a2) * t + a1) * t * (-x * x).exp());
    sign * y
}

/// C5 — estimated strategy capacity (KRW): how much capital the strategy could
/// deploy before its orders would exceed `participation_rate` of typical daily
/// traded value. Sums each symbol's average daily traded value (close × volume)
/// and applies the participation cap. A rough ADV-based proxy, but far more
/// honest than the previous hardcoded 0. Returns 0 when no volume is available.
pub(crate) fn estimate_capacity_krw(
    per_symbol_avg_daily_value: &[f64],
    participation_rate: f64,
) -> f64 {
    let rate = if participation_rate.is_finite() {
        participation_rate.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let total_adv: f64 = per_symbol_avg_daily_value
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    (total_adv * rate).max(0.0)
}

pub(crate) fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub(crate) fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn sample_request() -> RunRequest {
        RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "test".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-05".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        }
    }

    #[test]
    fn drawdown_recovery_counts_periods_until_new_high() {
        let values = vec![100.0, 120.0, 90.0, 95.0, 121.0];
        assert_eq!(drawdown_recovery_periods(&values), 2.0);
    }

    #[test]
    fn benchmark_statistics_match_identical_curves() {
        let equity_curve = BTreeMap::from([
            ("2024-01-02".to_string(), 100.0),
            ("2024-01-03".to_string(), 110.0),
            ("2024-01-04".to_string(), 121.0),
            ("2024-01-05".to_string(), 108.9),
        ]);
        let benchmark_curve = BTreeMap::from([
            ("2024-01-02".to_string(), 0.0),
            ("2024-01-03".to_string(), 10.0),
            ("2024-01-04".to_string(), 21.0),
            ("2024-01-05".to_string(), 8.9),
        ]);

        let stats = benchmark_statistics(&equity_curve, Some(&benchmark_curve), 100.0, 252.0);
        assert!((stats.beta - 1.0).abs() < 1e-9);
        assert!(stats.alpha.abs() < 1e-9);
        assert!(stats.information_ratio.abs() < 1e-9);
        assert!(stats.tracking_error.abs() < 1e-9);
    }

    #[test]
    fn capacity_applies_participation_cap_to_total_adv() {
        // Two symbols, 100M and 50M avg daily value, 10% participation → 15M.
        assert_eq!(
            estimate_capacity_krw(&[100_000_000.0, 50_000_000.0], 0.10),
            15_000_000.0
        );
        // No volume → 0 (honest, not a fabricated number).
        assert_eq!(estimate_capacity_krw(&[0.0, 0.0], 0.10), 0.0);
        // Rate is clamped to [0,1].
        assert_eq!(estimate_capacity_krw(&[100.0], 5.0), 100.0);
    }

    #[test]
    fn build_metrics_uses_percentage_trade_statistics() {
        let req = sample_request();
        let equity_curve = BTreeMap::from([
            ("2024-01-02".to_string(), 100.0),
            ("2024-01-03".to_string(), 110.0),
        ]);

        let metrics =
            build_performance_metrics(&req, &equity_curve, None, &[10.0], &[10.0], 0.0, 100.0, 2);

        assert_eq!(metrics.trading.win_rate, 100.0);
        assert_eq!(metrics.trading.avg_win, 10.0);
        assert_eq!(metrics.trading.avg_loss, 0.0);
        assert_eq!(metrics.trading.expectancy, 10.0);
        assert_eq!(metrics.other.portfolio_turnover, 100.0);
    }
}
