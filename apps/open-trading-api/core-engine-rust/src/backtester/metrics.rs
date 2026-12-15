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

/// 벤치마크 곡선이 없거나 분봉이면 `None`(JSON `null`) — 0.0 으로 꾸미지 않는다.
#[derive(Debug, Clone, Serialize, Default)]
pub struct GreeksMetrics {
    pub alpha: Option<f64>,
    pub beta: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct VolatilityMetrics {
    pub annual_std_dev: f64,
    pub annual_variance: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BenchmarkMetrics {
    pub information_ratio: Option<f64>,
    pub tracking_error: Option<f64>,
    pub treynor_ratio: Option<f64>,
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
    /// 청산 거래의 평균 보유 봉 수·일수. 청산 거래가 없으면 `None`(JSON `null`).
    pub avg_holding_bars: Option<f64>,
    pub avg_holding_days: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OtherMetrics {
    pub total_fees: f64,
    pub portfolio_turnover: f64,
    pub estimated_capacity: f64,
    /// 무낙폭 `0`, 낙폭 후 미복구 `None`(JSON `null`), 복구까지 걸린 봉 수.
    pub drawdown_recovery: Option<f64>,
}

pub(crate) fn build_performance_metrics(
    req: &RunRequest,
    equity_curve: &BTreeMap<i64, f64>,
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
        .map(|interval| interval.periods_per_year(req.stream_minutes_per_day()))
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
    let derived = |pick: fn(&BenchmarkDerived) -> f64, digits: fn(f64) -> f64| benchmark_stats.as_ref().map(|d| digits(pick(d)));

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
            alpha: derived(|d| d.alpha, round4),
            beta: derived(|d| d.beta, round4),
        },
        volatility: VolatilityMetrics {
            // 비율(0.271 = 27.1%)로 통일한다. 종전에는 여기만 ×100 을 해서
            // 퍼센트로 나갔고, 같은 값이 LEAN 0.271 / Rust 32.79 로 보였다.
            annual_std_dev: round4(stddev(&daily_returns) * periods_per_year.sqrt()),
            annual_variance: round4(variance(&daily_returns) * periods_per_year),
        },
        benchmark: BenchmarkMetrics {
            information_ratio: derived(|d| d.information_ratio, round4),
            tracking_error: derived(|d| d.tracking_error, round4),
            treynor_ratio: derived(|d| d.treynor_ratio, round4),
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
            avg_holding_bars: None,
            avg_holding_days: None,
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

/// 곡선·체결 시각 키. 일/주/월/연봉은 `YYYY-MM-DD`, 장중 분봉은 시장 시간대
/// (KR `Asia/Seoul`, US `America/New_York`)의 오프셋 포함 ISO-8601
/// (`2026-11-01T01:30:00-04:00`). 11월 DST 폴백의 같은 벽시계 두 시각이 오프셋으로 구분된다.
pub(crate) fn candle_time_key_for_market(ts: i64, interval: CandleInterval, is_us: bool) -> String {
    let Some(utc) = chrono::DateTime::from_timestamp(ts, 0) else {
        return "1970-01-01".to_string();
    };
    if !interval.is_intraday() {
        return utc.date_naive().format("%Y-%m-%d").to_string();
    }
    let zone = if is_us { chrono_tz::America::New_York } else { chrono_tz::Asia::Seoul };
    utc.with_timezone(&zone).format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// 오프셋 없는 옛 장중 키(`YYYY-MM-DDTHH:MM:SS`, `YYYY-MM-DD HH:MM`) 후보. 하위 호환 조회 전용이며
/// 11월 폴백처럼 같은 벽시계가 두 시각을 가리키는 모호 구간은 비워 둔다(오프셋 키만 유효).
/// 옛 KR 키는 UTC 벽시계, 옛 US 키는 ET 벽시계였다.
pub(crate) fn legacy_naive_time_keys(ts: i64, interval: CandleInterval, is_us: bool) -> Vec<String> {
    use chrono::TimeZone;
    if !interval.is_intraday() {
        return Vec::new();
    }
    let Some(utc) = chrono::DateTime::from_timestamp(ts, 0) else {
        return Vec::new();
    };
    let wall = if is_us {
        let wall = utc.with_timezone(&chrono_tz::America::New_York).naive_local();
        if chrono_tz::America::New_York.from_local_datetime(&wall).single().is_none() {
            return Vec::new();
        }
        wall
    } else {
        utc.naive_utc()
    };
    vec![wall.format("%Y-%m-%dT%H:%M:%S").to_string(), wall.format("%Y-%m-%d %H:%M").to_string()]
}

/// 곡선 내부 키(epoch 초). 일 이상 봉은 UTC 날짜 자정으로 맞춰 날짜 키와 1:1 이다.
pub(crate) fn curve_epoch_key(ts: i64, interval: CandleInterval) -> i64 {
    if interval.is_intraday() { ts } else { ts.div_euclid(86_400) * 86_400 }
}

/// `YYYY-MM-DD`(UTC 자정) 또는 오프셋 포함 ISO-8601 곡선 키를 epoch 초로 읽는다.
pub(crate) fn parse_curve_key_epoch(key: &str) -> Option<i64> {
    if let Ok(date) = chrono::NaiveDate::parse_from_str(key, "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
    }
    chrono::DateTime::parse_from_rfc3339(key).ok().map(|at| at.timestamp())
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

/// 무낙폭(빈·단일 곡선 포함) `Some(0)`, 최대 낙폭 뒤 고점을 되찾으면 `Some(걸린 봉 수)`,
/// 끝까지 되찾지 못하면 `None`.
fn drawdown_recovery_periods(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return Some(0.0);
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

    let start_index = match trough_index {
        Some(index) => index,
        None => return Some(0.0),
    };

    values
        .iter()
        .copied()
        .enumerate()
        .skip(start_index)
        .find(|(_, value)| *value >= recovery_target)
        .map(|(offset, _)| (offset - start_index) as f64)
}

fn sharpe_ratio(returns: &[f64], periods_per_year: f64) -> f64 {
    let std = stddev(returns);
    if std <= f64::EPSILON {
        return 0.0;
    }
    average(returns) / std * periods_per_year.max(1.0).sqrt()
}

/// MAR=0, 전체 표본 하방편차 `sqrt(Σ min(0,r)² / N)` — LEAN `shared_metrics.py` 와 같은 식.
fn sortino_ratio(returns: &[f64], periods_per_year: f64) -> f64 {
    if returns.is_empty() {
        return 0.0;
    }
    let downside_sq_sum: f64 = returns
        .iter()
        .map(|&r| {
            let d = r.min(0.0);
            d * d
        })
        .sum();
    let downside_dev = (downside_sq_sum / returns.len() as f64).sqrt();
    if downside_dev > 1e-12 {
        average(returns) / downside_dev * periods_per_year.max(1.0).sqrt()
    } else {
        0.0
    }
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

/// 벤치마크 곡선이 없거나 겹치는 구간이 모자라면 `None` — 0 으로 꾸미지 않는다.
fn benchmark_statistics(
    equity_curve: &BTreeMap<i64, f64>,
    benchmark_curve: Option<&BTreeMap<String, f64>>,
    initial_capital: f64,
    periods_per_year: f64,
) -> Option<BenchmarkDerived> {
    let benchmark_curve = benchmark_curve?;
    let (strategy_returns, benchmark_returns) =
        aligned_return_series(equity_curve, benchmark_curve, initial_capital)?;
    if strategy_returns.len() < 2 || strategy_returns.len() != benchmark_returns.len() {
        return None;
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

    Some(BenchmarkDerived {
        alpha,
        beta,
        information_ratio,
        tracking_error,
        treynor_ratio,
    })
}

fn aligned_return_series(
    equity_curve: &BTreeMap<i64, f64>,
    benchmark_curve: &BTreeMap<String, f64>,
    initial_capital: f64,
) -> Option<(Vec<f64>, Vec<f64>)> {
    let benchmark_by_epoch: BTreeMap<i64, f64> = benchmark_curve
        .iter()
        .filter_map(|(key, pct)| parse_curve_key_epoch(key).map(|ts| (ts, *pct)))
        .collect();
    let (strategy_values, benchmark_values): (Vec<f64>, Vec<f64>) = equity_curve
        .iter()
        .filter_map(|(ts, value)| {
            benchmark_by_epoch
                .get(ts)
                .map(|pct| (*value, initial_capital * (1.0 + (pct / 100.0))))
        })
        .unzip();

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

/// Same series is asserted in LEAN `test_bt116_intraday_benchmark.py` (Rust ↔ LEAN parity).
#[test]
fn benchmark_statistics_minute_parity() {
    let key = |minute: u32| format!("2026-01-05T09:{minute:02}:00+09:00");
    let minutes = [5_u32, 10, 15, 20, 25];
    let equity: BTreeMap<i64, f64> = minutes.iter().zip([100.0, 101.0, 100.5, 102.0, 103.0])
        .map(|(m, v)| (parse_curve_key_epoch(&key(*m)).unwrap(), v)).collect();
    let bench: BTreeMap<String, f64> = minutes.iter().zip([0.0, 0.5, 0.2, 1.1, 1.0])
        .map(|(m, v)| (key(*m), v)).collect();
    let ppy = CandleInterval::Minute(5).periods_per_year(390.0);
    let stats = benchmark_statistics(&equity, Some(&bench), 100.0, ppy).unwrap();
    assert_eq!(
        [round4(stats.alpha), round4(stats.beta), round4(stats.information_ratio), round4(stats.tracking_error), round4(stats.treynor_ratio)],
        [84.0576, 1.2663, 152.1699, 63.8461, 115.5584],
    );
    // One shared timestamp short of two returns -> no value (never 0).
    let two: BTreeMap<String, f64> = [5_u32, 10].iter().map(|m| (key(*m), 0.0)).collect();
    assert!(benchmark_statistics(&equity, Some(&two), 100.0, ppy).is_none());
}

#[test]
fn probabilistic_sharpe_uses_per_period_ratio() {
    // Four returns: mean 1%, std 1%, skew 0, kurtosis 1. z = sqrt(3).
    let req = RunRequest { initial_capital: 100.0, interval: "1d".into(), ..Default::default() };
    let curve = BTreeMap::from([
        (1_i64,100.0), (2,100.0), (3,102.0),
        (4,102.0), (5,104.04),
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

/// 최적화 목적함수 점수에 쓰는 지표 묶음. 구간(곡선 일부)만으로 계산해 그 구간 밖
/// 자료가 점수에 섞이지 않는다.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ObjectiveScores {
    pub sharpe: f64,
    pub sortino: f64,
    pub calmar: f64,
    pub total_return: f64,
    pub profit_factor: f64,
    pub max_drawdown: f64,
    pub annual_return: f64,
}

/// `values`(자본 곡선 값, 시작 기준점 포함 가능)와 구간의 실현 손익으로 목적함수 지표를 계산한다.
pub(crate) fn objective_scores(
    initial: f64,
    values: &[f64],
    realized_profits: &[f64],
    periods_per_year: f64,
) -> ObjectiveScores {
    let returns = daily_return_series(values);
    let final_capital = values.last().copied().unwrap_or(initial);
    let drawdown = max_drawdown(values);
    let annual = annualized_return(initial, final_capital, values.len(), periods_per_year);
    let wins: f64 = realized_profits.iter().copied().filter(|v| *v > 0.0).sum();
    let losses: f64 = realized_profits.iter().copied().filter(|v| *v < 0.0).map(f64::abs).sum();
    let profit_factor = if losses <= 0.0 {
        if wins > 0.0 { f64::INFINITY } else { 0.0 }
    } else {
        wins / losses.max(f64::EPSILON)
    };
    ObjectiveScores {
        sharpe: sharpe_ratio(&returns, periods_per_year),
        sortino: sortino_ratio(&returns, periods_per_year),
        calmar: if drawdown > f64::EPSILON { annual / drawdown } else { 0.0 },
        total_return: percent_change(initial, final_capital),
        profit_factor,
        max_drawdown: drawdown,
        annual_return: annual,
    }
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
        assert_eq!(drawdown_recovery_periods(&values), Some(2.0));
    }

    #[test]
    fn drawdown_recovery_distinguishes_no_drawdown_from_unrecovered() {
        assert_eq!(drawdown_recovery_periods(&[]), Some(0.0));
        assert_eq!(drawdown_recovery_periods(&[100.0]), Some(0.0));
        assert_eq!(drawdown_recovery_periods(&[100.0, 101.0, 105.0]), Some(0.0));
        // 낙폭 뒤 고점을 끝까지 되찾지 못하면 0 이 아니라 None(미복구).
        assert_eq!(drawdown_recovery_periods(&[100.0, 120.0, 90.0, 95.0, 110.0]), None);
    }

    #[test]
    fn sortino_uses_mar_zero_downside_deviation_over_the_full_sample() {
        // returns: +10%, -5%, +5%, -10% → downside_sq = 0.0025 + 0.01 over N=4.
        let returns = [0.10, -0.05, 0.05, -0.10];
        let downside_dev = ((0.05_f64.powi(2) + 0.10_f64.powi(2)) / 4.0).sqrt();
        let expected = 0.0 / downside_dev * 252.0_f64.sqrt();
        assert!((sortino_ratio(&returns, 252.0) - expected).abs() < 1e-12);
        let returns = [0.02, -0.01, 0.03, -0.02];
        let downside_dev = ((0.01_f64.powi(2) + 0.02_f64.powi(2)) / 4.0).sqrt();
        let expected = 0.005 / downside_dev * 252.0_f64.sqrt();
        assert!((sortino_ratio(&returns, 252.0) - expected).abs() < 1e-12);
        assert_eq!(sortino_ratio(&[0.01, 0.02], 252.0), 0.0);
    }

    #[test]
    fn minute_periods_per_year_follow_the_real_bar_stream() {
        let minute = CandleInterval::Minute(5);
        assert_eq!(minute.periods_per_year(390.0), 252.0 * 78.0);
        assert_eq!(minute.periods_per_year(720.0), 252.0 * 144.0);
        assert_eq!(minute.periods_per_year(960.0), 252.0 * 192.0);
        assert_eq!(minute.periods_per_year(1440.0), 252.0 * 288.0);
        assert_eq!(CandleInterval::Daily.periods_per_year(1440.0), 252.0);
        let mut req = RunRequest { interval: "5m".into(), ..Default::default() };
        assert_eq!(req.stream_minutes_per_day(), 390.0);
        req.venue = Some("nxt".into());
        assert_eq!(req.stream_minutes_per_day(), 720.0);
        req.venue = Some("unified".into());
        assert_eq!(req.stream_minutes_per_day(), 720.0);
        req.market = "us".into();
        assert_eq!(req.stream_minutes_per_day(), 960.0);
        req.session = Some("regular".into());
        assert_eq!(req.stream_minutes_per_day(), 960.0);
        req.session = Some("daytime".into());
        assert_eq!(req.stream_minutes_per_day(), 1440.0);
    }

    #[test]
    fn minute_time_keys_carry_the_market_offset_and_separate_the_dst_fall_back() {
        let m = CandleInterval::Minute(5);
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        assert_eq!(candle_time_key_for_market(at("2026-03-04T00:05:00Z"), m, false), "2026-03-04T09:05:00+09:00");
        let keys: Vec<String> = ["2026-11-01T05:05:00Z", "2026-11-01T05:30:00Z", "2026-11-01T06:05:00Z", "2026-11-01T06:30:00Z"]
            .iter().map(|t| candle_time_key_for_market(at(t), m, true)).collect();
        assert_eq!(keys, ["2026-11-01T01:05:00-04:00", "2026-11-01T01:30:00-04:00", "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-05:00"]);
        assert_eq!(candle_time_key_for_market(at("2026-03-04T15:00:00Z"), CandleInterval::Daily, true), "2026-03-04");
        for key in &keys {
            assert!(parse_curve_key_epoch(key).is_some());
        }
        assert_eq!(parse_curve_key_epoch("2026-03-04"), Some(at("2026-03-04T00:00:00Z")));
    }

    #[test]
    fn benchmark_statistics_match_identical_curves() {
        let day = |d: &str| parse_curve_key_epoch(d).unwrap();
        let equity_curve = BTreeMap::from([
            (day("2024-01-02"), 100.0),
            (day("2024-01-03"), 110.0),
            (day("2024-01-04"), 121.0),
            (day("2024-01-05"), 108.9),
        ]);
        let benchmark_curve = BTreeMap::from([
            ("2024-01-02".to_string(), 0.0),
            ("2024-01-03".to_string(), 10.0),
            ("2024-01-04".to_string(), 21.0),
            ("2024-01-05".to_string(), 8.9),
        ]);

        assert!(benchmark_statistics(&equity_curve, None, 100.0, 252.0).is_none());
        let stats = benchmark_statistics(&equity_curve, Some(&benchmark_curve), 100.0, 252.0).unwrap();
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
            (parse_curve_key_epoch("2024-01-02").unwrap(), 100.0),
            (parse_curve_key_epoch("2024-01-03").unwrap(), 110.0),
        ]);

        let metrics =
            build_performance_metrics(&req, &equity_curve, None, &[10.0], &[10.0], 0.0, 100.0, 2);

        // 벤치마크 곡선이 없으면 알파·베타 등은 0.0 이 아니라 null 이다.
        assert_eq!(metrics.greeks.alpha, None);
        assert_eq!(metrics.greeks.beta, None);
        assert_eq!(metrics.benchmark.tracking_error, None);
        assert_eq!(metrics.other.drawdown_recovery, Some(0.0));
        assert_eq!(metrics.trading.win_rate, 100.0);
        assert_eq!(metrics.trading.avg_win, 10.0);
        assert_eq!(metrics.trading.avg_loss, 0.0);
        assert_eq!(metrics.trading.expectancy, 10.0);
        assert_eq!(metrics.other.portfolio_turnover, 100.0);
    }
}

/// 청산 거래의 평균 보유 봉 수·일수(소수 2자리). 보유 기록이 있는 청산 거래가 없으면 `(None, None)`.
pub(crate) fn average_holding(trades: &[super::report::TradeInfo]) -> (Option<f64>, Option<f64>) {
    let bars: Vec<f64> = trades.iter().filter_map(|t| t.holding_bars).map(|b| b as f64).collect();
    let days: Vec<f64> = trades.iter().filter_map(|t| t.holding_days).collect();
    let mean = |values: &[f64]| (!values.is_empty()).then(|| round2(values.iter().sum::<f64>() / values.len() as f64));
    (mean(&bars), mean(&days))
}

/// equity 곡선을 시장 시간대 연·월로 나눠 기간별 수익률을 구한다. 첫 기간의 기준은
/// `initial_capital`, 이후는 직전 기간 말 자본이다. 기준이 0 이하이면 0.0.
pub(crate) fn period_returns(
    equity_curve: &BTreeMap<i64, f64>,
    initial_capital: f64,
    interval: CandleInterval,
    is_us: bool,
) -> (Vec<super::report::MonthlyReturnRow>, Vec<super::report::YearlyReturnRow>) {
    use chrono::Datelike;
    let local_date = |ts: i64| -> Option<chrono::NaiveDate> {
        let utc = chrono::DateTime::from_timestamp(ts, 0)?;
        Some(if !interval.is_intraday() {
            utc.date_naive()
        } else if is_us {
            utc.with_timezone(&chrono_tz::America::New_York).date_naive()
        } else {
            utc.with_timezone(&chrono_tz::Asia::Seoul).date_naive()
        })
    };
    let mut month_end: Vec<((i32, u32), f64)> = Vec::new();
    for (ts, value) in equity_curve {
        let Some(date) = local_date(*ts) else { continue };
        if !value.is_finite() {
            continue;
        }
        let key = (date.year(), date.month());
        match month_end.last_mut() {
            Some((last, end)) if *last == key => *end = *value,
            _ => month_end.push((key, *value)),
        }
    }
    let change = |start: f64, end: f64| {
        if start.is_finite() && start > 0.0 && end.is_finite() { round2((end / start - 1.0) * 100.0) } else { 0.0 }
    };
    let mut monthly = Vec::new();
    let mut prev = initial_capital;
    for ((year, month), end) in &month_end {
        monthly.push(super::report::MonthlyReturnRow {
            year: *year,
            month: *month,
            return_pct: change(prev, *end),
            start_equity: round2(prev),
            end_equity: round2(*end),
        });
        prev = *end;
    }
    let mut yearly: Vec<super::report::YearlyReturnRow> = Vec::new();
    let mut prev = initial_capital;
    for ((year, _), end) in &month_end {
        match yearly.last_mut() {
            Some(row) if row.year == *year => {
                row.end_equity = round2(*end);
                row.return_pct = change(row.start_equity, *end);
            }
            _ => yearly.push(super::report::YearlyReturnRow {
                year: *year,
                return_pct: change(prev, *end),
                start_equity: round2(prev),
                end_equity: round2(*end),
            }),
        }
        prev = *end;
    }
    (monthly, yearly)
}
