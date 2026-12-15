use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::Result;

use crate::{
    candle::Candle,
    dsl::Condition,
    graph_runtime::model::{RuntimeGraphPlan, RuntimeSeriesContext},
};

use super::{
    metrics::{build_performance_metrics, estimate_capacity_krw, percent_change, round2},
    portfolio::run_single_symbol,
    report::{BacktestAssumptions, BacktestResult, ResultBenchmark},
    RunRequest,
};

/// Average daily traded value (close × volume) over a symbol's candles. Basis
/// for the C5 capacity estimate.
fn average_daily_traded_value(candles: &[Candle]) -> f64 {
    let values: Vec<f64> = candles
        .iter()
        .map(|c| c.close * c.volume)
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

/// Single-series backtest (no external series context). Simple strategies and
/// single-timeframe graphs go through here; `run_with_series` handles multi-series.
pub fn run(
    req: &RunRequest,
    candles_by_symbol: &HashMap<String, Vec<Candle>>,
    buy: Option<&Condition>,
    sell: Option<&Condition>,
    graph_plan: Option<&RuntimeGraphPlan>,
    benchmark_curve: Option<&BTreeMap<String, f64>>,
) -> Result<BacktestResult> {
    run_with_series(
        req,
        candles_by_symbol,
        buy,
        sell,
        graph_plan,
        benchmark_curve,
        &HashMap::new(),
    )
}

/// Multi-series backtest: each symbol may carry a `RuntimeSeriesContext` (KOSPI 일봉
/// regime, self 일봉 alongside a 15분 base …) that the graph runtime evaluates via
/// `evaluate_graph_plan_with_context`. An empty map degrades to `run` behaviour.
pub fn run_with_series(
    req: &RunRequest,
    candles_by_symbol: &HashMap<String, Vec<Candle>>,
    buy: Option<&Condition>,
    sell: Option<&Condition>,
    graph_plan: Option<&RuntimeGraphPlan>,
    benchmark_curve: Option<&BTreeMap<String, f64>>,
    series_context_by_symbol: &HashMap<String, RuntimeSeriesContext>,
) -> Result<BacktestResult> {
    if let Some(reason) = graph_plan.and_then(super::historical_unsupported_reason) {
        anyhow::bail!(reason);
    }
    super::provider_gaps::require_signal(req, candles_by_symbol)?;
    let candle_interval = req.candle_interval()?;
    if let Some(plan) = graph_plan {
        plan.risk.policy.validate(candle_interval.is_intraday()).map_err(anyhow::Error::msg)?;
        if plan.order.is_some() && req.fill_model == "order_book" {
            anyhow::bail!("ORDER_TYPE_FILL_MODEL_UNSUPPORTED: strategy.order limit/stop cannot be combined with fill_model order_book");
        }
        if plan.requires_session_context() {
            let session = req.session.as_deref().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow::anyhow!(crate::backtest_api::SESSION_CONTEXT_REQUIRED))?;
            crate::session_evaluation::SessionContracts::load()?.session(session).map_err(anyhow::Error::msg)?;
        }
    }
    if !req.is_us() {
        for symbol in &req.symbols {
            if !req.krx_instruments.contains_key(symbol) {
                return Err(anyhow::anyhow!("KRX_TICK_METADATA_UNAVAILABLE: {symbol}"));
            }
        }
    }
    // Every market validates its candle timestamps: a non-epoch `ts` must fail
    // before the portfolio slices it into a trading date.
    for symbol in &req.symbols {
        for candle in candles_by_symbol.get(symbol).into_iter().flatten() {
            let at = chrono::DateTime::from_timestamp(candle.ts, 0)
                .ok_or_else(|| anyhow::anyhow!("CANDLE_TIMESTAMP_UNSUPPORTED: {symbol} {}", candle.ts))?;
            if let Some(instrument) = req.krx_instruments.get(symbol).filter(|_| !req.is_us()) {
                let date = if candle_interval.is_intraday() { at.with_timezone(&chrono_tz::Asia::Seoul).date_naive() } else { at.date_naive() };
                super::krx_tick::tick_size(candle.close, &date.to_string(), instrument)?;
            }
        }
    }
    // One contract load per request; every symbol reuses the same definition.
    let session_definition = match req.session.as_deref() {
        Some(session) => Some(
            crate::session_evaluation::SessionContracts::load()
                .map_err(anyhow::Error::msg)?
                .session(session)
                .map_err(anyhow::Error::msg)?
                .clone(),
        ),
        None => None,
    };
    let symbol_count = req.symbols.len().max(1) as f64;
    let allocation = req.initial_capital / symbol_count;

    let mut total_fees = 0.0;
    let mut total_turnover = 0.0;
    let mut realized_profits = Vec::new();
    let mut realized_profit_percents = Vec::new();
    let mut all_trades = Vec::new();
    let mut open_positions = Vec::new();
    let mut per_symbol_adv = Vec::new();
    let mut missing_book_signals: BTreeMap<String, usize> = BTreeMap::new();
    let base_context = RuntimeSeriesContext {
        base_timeframe: crate::graph_runtime::model::normalize_series_timeframe(&req.interval, "1d"),
        market: Some(crate::indicator_context::EvalMarket::new(req.is_us())),
        ..Default::default()
    };
    let context_for = |symbol: &String| {
        series_context_by_symbol.get(symbol).or_else(|| graph_plan.map(|_| &base_context))
    };
    for symbol in &req.symbols {
        if let Some(candles) = candles_by_symbol.get(symbol).filter(|c| !c.is_empty()) {
            per_symbol_adv.push(average_daily_traded_value(candles));
        }
    }

    let mut rebalance_events = Vec::new();
    let mut portfolio_risk_summary = None;
    // 포트폴리오 위험 규칙은 단일 현금 풀 원장에서만 지킬 수 있다. 종목별 독립 슬리브(`equal_static`)에서
    // 여러 종목에 걸쳐 조용히 무시되지 않도록 여기서도 거절한다(HTTP 사전 점검과 같은 규칙의 이중 방어).
    let portfolio_risk_on = graph_plan.is_some_and(|plan| plan.has_portfolio_risk_rules());
    let equal_static = req.portfolio_allocation.is_empty() || req.portfolio_allocation == "equal_static";
    if portfolio_risk_on && equal_static && req.dynamic_universe.is_none() && req.symbols.len() >= 2 {
        return Err(anyhow::Error::msg(super::PORTFOLIO_RISK_NEEDS_SHARED_CASH));
    }
    // 종목 하나인 `equal_static` 도 위험 규칙이 켜져 있으면 같은 원장 경로(리밸런싱 없음)로 실행해 같은 게이트를 쓴다.
    let use_ledger = req.dynamic_universe.is_some()
        || matches!(req.portfolio_allocation.as_str(), "equal_rebalance" | "shared_cash")
        || (portfolio_risk_on && equal_static);
    let aggregate_curve = if use_ledger {
        // 단일 공유 현금 풀의 통합 타임스텝 원장. 종목별 곡선을 사후에 스케일하지 않고
        // 실제 주문·비용·보유 수량으로 총자산을 계산한다.
        let contexts: Vec<_> = req.symbols.iter().map(&context_for).collect();
        let outcome = if let Some(config) = &req.dynamic_universe {
            let (outcome, events) = super::portfolio::run_dynamic_ledger(
                req,
                candles_by_symbol,
                buy,
                sell,
                graph_plan,
                &contexts,
                session_definition.as_ref(),
                candle_interval,
                config,
            )
            .map_err(anyhow::Error::msg)?;
            rebalance_events = events;
            outcome
        } else {
            super::portfolio::run_portfolio_ledger(
                req,
                candles_by_symbol,
                buy,
                sell,
                graph_plan,
                &contexts,
                session_definition.as_ref(),
                candle_interval,
                (req.portfolio_allocation == "equal_rebalance").then(|| req.rebalance_every_bars.unwrap_or(20).max(1)),
            )
            .map_err(anyhow::Error::msg)?
        };
        portfolio_risk_summary = outcome.risk.clone();
        for (symbol, stats) in req.symbols.iter().zip(outcome.stats) {
            total_fees += stats.fees;
            total_turnover += stats.turnover;
            realized_profits.extend(stats.realized_profits);
            realized_profit_percents.extend(stats.realized_profit_percents);
            all_trades.extend(stats.trades);
            open_positions.extend(stats.open_position);
            if stats.missing_book_snapshot_signals > 0 {
                missing_book_signals.insert(symbol.clone(), stats.missing_book_snapshot_signals);
            }
        }
        let mut curve = outcome.curve;
        // 일 이상 봉은 시작일 기준점을 두되, 분봉 곡선에는 합성 날짜 키를 섞지 않는다.
        if !candle_interval.is_intraday() || curve.is_empty() {
            if let Some(start) = start_epoch(&req.start_date) {
                curve.entry(start).or_insert(req.initial_capital);
            }
        }
        curve
    } else {
        let mut symbol_curves = Vec::new();
        for symbol in &req.symbols {
            let curve = match candles_by_symbol.get(symbol) {
                Some(candles) if !candles.is_empty() => {
                    let (curve, stats) = run_single_symbol(
                        symbol,
                        allocation,
                        candles,
                        buy,
                        sell,
                        graph_plan,
                        context_for(symbol),
                        session_definition.as_ref(),
                        req,
                        candle_interval,
                    ).map_err(anyhow::Error::msg)?;
                    total_fees += stats.fees;
                    total_turnover += stats.turnover;
                    realized_profits.extend(stats.realized_profits);
                    realized_profit_percents.extend(stats.realized_profit_percents);
                    all_trades.extend(stats.trades);
                    open_positions.extend(stats.open_position);
                    if stats.missing_book_snapshot_signals > 0 {
                        missing_book_signals.insert(symbol.clone(), stats.missing_book_snapshot_signals);
                    }
                    curve
                }
                _ => BTreeMap::new(),
            };
            symbol_curves.push(curve);
        }
        aggregate_curves(&symbol_curves, allocation, start_epoch(&req.start_date), candle_interval.is_intraday())
    };
    let mut aggregate_curve = aggregate_curve;

    if aggregate_curve.is_empty() {
        if let Some(start) = start_epoch(&req.start_date) {
            aggregate_curve.insert(start, req.initial_capital);
        }
    }

    let final_capital = aggregate_curve
        .values()
        .last()
        .copied()
        .unwrap_or(req.initial_capital);
    let net_profit = final_capital - req.initial_capital;
    let net_profit_percent = percent_change(req.initial_capital, final_capital);
    let mut performance_metrics = build_performance_metrics(
        req,
        &aggregate_curve,
        benchmark_curve,
        &realized_profits,
        &realized_profit_percents,
        total_fees,
        total_turnover,
        all_trades.len(),
    );
    // 분봉 곡선이 equity_curve 와 겹치는 시각이 2개 미만이면 지표가 `-` 이므로
    // 곡선·식별자도 함께 비운다(곡선만 붙고 지표가 비는 불일치 방지).
    let benchmark_curve = benchmark_curve
        .filter(|_| !candle_interval.is_intraday() || performance_metrics.greeks.beta.is_some());
    // C5: ADV-based capacity estimate (10% participation) replacing the former
    // hardcoded 0.0, so the report shows roughly how much capital the strategy
    // can absorb before order size dominates the symbols' daily liquidity.
    performance_metrics.other.estimated_capacity =
        round2(estimate_capacity_krw(&per_symbol_adv, 0.10));
    let (avg_holding_bars, avg_holding_days) = super::metrics::average_holding(&all_trades);
    performance_metrics.trading.avg_holding_bars = avg_holding_bars;
    performance_metrics.trading.avg_holding_days = avg_holding_days;
    let (monthly_returns, yearly_returns) = super::metrics::period_returns(
        &aggregate_curve,
        req.initial_capital,
        candle_interval,
        req.is_us(),
    );

    // 감자·재상장 점프 경고 — 요청 구간(신호 구간) 안의 점프만 본다.
    // 워밍업 프리롤의 점프는 지표만 물들이고 손익에는 직접 안 닿는다.
    let signal_start_ts =
        crate::backtester::data_loader::request_start_bound_ts(req).unwrap_or(i64::MIN);
    let mut data_warnings = Vec::new();
    for (symbol, candles) in candles_by_symbol {
        let in_window: Vec<Candle> = candles
            .iter()
            .copied()
            .filter(|c| c.ts >= signal_start_ts)
            .collect();
        for (ts, ratio) in crate::candle_store::scan_corporate_event_jumps(&in_window) {
            let day = chrono::DateTime::<chrono::Utc>::from_timestamp(ts, 0)
                .map(|dt| dt.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| ts.to_string());
            data_warnings.push(format!(
                "{symbol} {day}: 직전 캔들 대비 종가가 {ratio:.2}배로 변했습니다. 이 구간을 포함한 수익률은 신뢰할 수 없습니다. 가격 변동 원인과 데이터를 확인해 주세요."
            ));
        }
    }
    if let Some(plan) = graph_plan {
        let base_tf = crate::graph_runtime::model::normalize_series_timeframe(&req.interval, "1d");
        for symbol in &req.symbols {
            data_warnings.extend(crate::graph_runtime::interpreter::missing_closed_series_messages(
                plan, &base_tf, series_context_by_symbol.get(symbol),
            ).into_iter().map(|message| format!("{symbol}: {message}")));
        }
    }
    let forming_missing: usize = series_context_by_symbol
        .values()
        .map(|c| c.forming_missing.lock().unwrap().len())
        .sum();
    if forming_missing > 0 {
        data_warnings.push(format!(
            "forming 자료 없음 {forming_missing}회: 진행 중인 기간봉을 만들 하위 주기 저장 자료가 없어 해당 조건을 값 없이 평가했습니다."
        ));
    }
    if let Some(note) = req
        .dynamic_membership
        .as_ref()
        .and_then(|handle| handle.provenance.as_ref())
        .and_then(|prov| prov.survivorship_note.as_ref())
    {
        data_warnings.push(note.clone());
    }
    data_warnings.sort();
    for evidence in &req.membership_evidence {
        if evidence.status == "ledger_unavailable" {
            data_warnings.push(format!("{}: 구성 이력 읽기 실패: {}. 이 결과는 구성 이력을 읽지 못한 채 계산됐습니다.",evidence.symbol,evidence.reason));
        } else if !crate::master::membership_status_verified(&evidence.status) {
            data_warnings.push(format!(
                "{}: 실행 기간의 종목 구성에 포함되었는지 확인할 수 없습니다. 종목 구성 자료를 확인해 주세요.",
                evidence.symbol
            ));
        } else if evidence.terminal_position_policy.as_deref()
            == Some("liquidate_at_last_observed_close")
        {
            data_warnings.push(format!(
                "{}: 거래 종료 기록이 있습니다(마지막 관측일 {}). 잔여 보유 수량에는 마지막 관측 종가로 청산하는 규칙을 적용합니다.",
                evidence.symbol,
                evidence.last_observed_date.as_deref().unwrap_or("확인 불가")
            ));
        }
    }
    for (symbol, count) in &missing_book_signals {
        data_warnings.push(format!(
            "{symbol}: 호가 데이터가 없는 신호 봉 {count}건은 주문을 미체결 처리했습니다. 호가 데이터를 확인해 주세요."
        ));
    }
    if req.fill_model == "order_book" {
        for symbol in &req.symbols {
            if req
                .book_snapshots
                .get(symbol)
                .is_none_or(|snapshots| snapshots.is_empty())
            {
                data_warnings.push(format!(
                    "{symbol}: 해당 시각의 호가 데이터가 없어 주문을 미체결 처리했습니다. 호가 데이터를 확인해 주세요."
                ));
            }
        }
    }
    if let Some(note) = req
        .dynamic_membership
        .as_ref()
        .and_then(|handle| handle.provenance.as_ref())
        .and_then(|prov| prov.survivorship_note.as_ref())
    {
        data_warnings.push(note.clone());
    }
    data_warnings.sort();
    data_warnings.dedup();

    let boundary_timezone = if candle_interval.is_intraday() {
        if req.is_us() {
            crate::us_session::ZONE_NAME
        } else {
            "Asia/Seoul"
        }
    } else {
        "UTC-date-label"
    };
    let validation = super::validation::build(
        &aggregate_curve,
        &all_trades,
        req.initial_capital,
        req.oos_fraction,
        req.bootstrap_samples,
        req.validation_seed,
        req.ruin_fraction,
        boundary_timezone,
        |ts| super::metrics::candle_time_key_for_market(ts, candle_interval, req.is_us()),
    );

    let commission_rates = req
        .symbols
        .iter()
        .map(|symbol| Ok((symbol.clone(), req.commission_rate_for(symbol).map_err(anyhow::Error::msg)?)))
        .collect::<Result<BTreeMap<String, f64>>>()?;

    Ok(BacktestResult {
        engine: "rust".to_string(),
        input_settings: None,
        run_id: crate::new_backtest_job_id(),
        strategy_id: req.strategy_id.clone(),
        strategy_name: req.strategy_name.clone(),
        start_date: req.start_date.clone(),
        end_date: req.end_date.clone(),
        interval: req.interval.clone(),
        assumptions: BacktestAssumptions {
            effective_risk_policy: graph_plan.map(|p| serde_json::to_value(&p.risk.policy).expect("risk snapshot")),
            symbols: req.symbols.clone(),
            start_date: req.start_date.clone(),
            end_date: req.end_date.clone(),
            interval: req.interval.clone(),
            market: req.market_label().to_string(),
            benchmark_target: ResultBenchmark::normalize_target(req.benchmark_target.as_deref()),
            session: req.session_label(),
            minute_input: (req.is_us() && req.candle_interval()?.is_intraday()).then(|| super::report::ChronologicalMinuteInput {
                input_minute_mode: req.us_minute_input_mode(),
                input_contract_version: 2,
                order_window: req.order_window(),
            }),
            venue: if req.is_us() {
                "us".to_string()
            } else {
                req.venue_label()
            },
            initial_capital: req.initial_capital,
            broker: req.costs.as_ref().and_then(|c| c.broker.clone()),
            commission_rate: req.costs.as_ref().map_or(Some(req.commission_rate), |c| c.commission_input),
            commission_rates,
            tax_rate: req.costs.as_ref().map_or(Some(req.tax_rate), |c| c.tax_rate_input),
            sell_tax_schedule: req.costs.as_ref().map(|c| c.sell_tax_schedule.clone()).unwrap_or_default(),
            us_sell_fees: req.costs.as_ref().and_then(|c| c.us_sell_fees.clone()),
            slippage: req.slippage,
            fee_schedule: req.fee_schedule.clone(),
            max_volume_participation_pct: req.max_volume_participation_pct,
            fill_model: if req.fill_model.is_empty() {
                "candle_close".to_string()
            } else {
                req.fill_model.clone()
            },
            dynamic_universe: req.dynamic_universe.clone(),
            dynamic_universe_provenance: req
                .dynamic_membership
                .as_ref()
                .and_then(|handle| handle.provenance.clone()),
            portfolio_allocation: if req.portfolio_allocation.is_empty() {
                "equal_static".to_string()
            } else {
                req.portfolio_allocation.clone()
            },
            rebalance_every_bars: req.rebalance_every_bars,
            membership_mode: req.membership_mode.clone(),
        },
        initial_capital: round2(req.initial_capital),
        final_capital: round2(final_capital),
        net_profit: round2(net_profit),
        net_profit_percent: round2(net_profit_percent),
        metrics: performance_metrics,
        equity_curve: super::OrderedCurve::from_epoch_curve(
            aggregate_curve.into_iter().map(|(ts, value)| (ts, round2(value))).collect(),
            candle_interval,
            req.is_us(),
        ),
        benchmark_curve: benchmark_curve.cloned(),
        benchmark: benchmark_curve.and_then(|_| {
            ResultBenchmark::resolve(
                req.market_label(),
                &req.symbols,
                &req.krx_instruments,
                candle_interval,
                req.benchmark_target.as_deref(),
            )
            .ok()
            .flatten()
        }),
        trades_count: all_trades.len(),
        trades: all_trades,
        monthly_returns,
        yearly_returns,
        open_positions,
        rebalance_events,
        validation,
        grid_search: None,
        walk_forward: None,
        fee_schedule: req.fee_schedule.clone(),
        membership_mode: req.membership_mode.clone(),
        membership_evidence: req.membership_evidence.clone(),
        data_warnings,
        preroll_diagnostics: Vec::new(),
        provider_gaps: req.provider_gap_context.as_ref().map(|c| c.result()),
        portfolio_risk_summary,
    })
}

fn start_epoch(start_date: &str) -> Option<i64> {
    super::metrics::parse_curve_key_epoch(start_date)
}

/// 종목별 epoch 곡선을 합친다. 일 이상 봉은 시작일 기준점을 타임라인에 넣고,
/// 분봉은 합성 날짜 키 없이 실제 봉 시각만 쓴다(전체가 비었을 때만 시작일).
fn aggregate_curves(
    symbol_curves: &[BTreeMap<i64, f64>],
    default_value: f64,
    start_key: Option<i64>,
    intraday: bool,
) -> BTreeMap<i64, f64> {
    let mut timeline = BTreeSet::new();
    if let Some(start) = start_key.filter(|_| !intraday) {
        timeline.insert(start);
    }
    for curve in symbol_curves {
        timeline.extend(curve.keys().copied());
    }
    if timeline.is_empty() {
        timeline.extend(start_key);
    }

    timeline
        .into_iter()
        .map(|ts| {
            let total = symbol_curves
                .iter()
                .map(|curve| carry_forward_value(curve, ts, default_value))
                .sum::<f64>();
            (ts, total)
        })
        .collect()
}

fn carry_forward_value(curve: &BTreeMap<i64, f64>, ts: i64, default_value: f64) -> f64 {
    curve
        .range(..=ts)
        .next_back()
        .map(|(_, value)| *value)
        .unwrap_or(default_value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_warnings_preserve_quality_and_missing_evidence() {
        let req = RunRequest {
            symbols: vec!["AAPL".into()],
            start_date: "2024-01-02".into(), end_date: "2024-01-03".into(),
            interval: "1d".into(), market: "us".into(),
            initial_capital: 1000.0, fill_model: "order_book".into(),
            membership_evidence: vec![crate::master::PointInTimeMembershipEvidence {
                symbol: "AAPL".into(), status: "unverified".into(), reason: "private_reason".into(),
                generation: None, requested_start: "2024-01-02".into(), requested_end: "2024-01-03".into(),
                source: None, first_observed_date: None, last_observed_date: None, terminal_position_policy: None,
            }],
            ..Default::default()
        };
        let start = chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let candles = HashMap::from([("AAPL".into(), vec![
            Candle::new(start, 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(start + 86400, 40.0, 40.0, 40.0, 40.0, 100.0),
        ])]);
        let result = run(&req, &candles, None, None, None, None).unwrap();
        assert_eq!(result.data_warnings.len(), 3);
        assert!(result.data_warnings.iter().any(|s| s.contains("수익률은 신뢰할 수 없습니다")));
        assert!(result.data_warnings.iter().any(|s| s.contains("종목 구성에 포함되었는지 확인할 수 없습니다")));
        assert!(result.data_warnings.iter().any(|s| s.contains("호가 데이터가 없어 주문을 미체결")));
        assert!(!result.data_warnings.join(" ").contains("private_reason"));
        assert_eq!(result.membership_evidence[0].status, "unverified");
        assert_eq!(result.membership_evidence[0].reason, "private_reason");
    }

    #[test]
    fn aggregate_curves_carry_forward_by_epoch_and_add_no_synthetic_start_key_for_minutes() {
        let a = BTreeMap::from([(100_i64, 10.0), (300, 30.0)]);
        let b = BTreeMap::from([(200_i64, 7.0)]);
        // 분봉: 합성 시작 키 없음. 늦게 시작한 종목은 배분 기본값(5)으로 이어 붙는다.
        let minute = aggregate_curves(&[a.clone(), b.clone()], 5.0, Some(0), true);
        assert_eq!(minute, BTreeMap::from([(100, 10.0 + 5.0), (200, 10.0 + 7.0), (300, 30.0 + 7.0)]));
        // 일 이상 봉: 시작일 기준점이 타임라인에 들어간다.
        let daily = aggregate_curves(&[a, b], 5.0, Some(0), false);
        assert_eq!(daily.keys().copied().collect::<Vec<_>>(), vec![0, 100, 200, 300]);
        assert_eq!(daily[&0], 10.0);
        // 전체가 비었을 때만 시작일이 대신 들어간다.
        assert_eq!(aggregate_curves(&[BTreeMap::new()], 5.0, Some(0), true), BTreeMap::from([(0, 5.0)]));
        assert_eq!(carry_forward_value(&BTreeMap::from([(10, 1.0)]), 9, 7.0), 7.0);
    }

    #[test]
    fn minute_runs_ignore_the_daily_benchmark_and_report_null_benchmark_metrics() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let candles = HashMap::from([("AAPL".to_string(), vec![
            Candle::new(at("2026-03-04T14:30:00Z"), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(at("2026-03-04T14:35:00Z"), 11.0, 11.0, 11.0, 11.0, 100.0),
            Candle::new(at("2026-03-04T14:40:00Z"), 12.0, 12.0, 12.0, 12.0, 100.0),
        ])]);
        let req = RunRequest {
            symbols: vec!["AAPL".into()], market: "us".into(), interval: "5m".into(),
            start_date: "2026-03-04".into(), end_date: "2026-03-04".into(), initial_capital: 1000.0, ..Default::default()
        };
        let daily_benchmark = BTreeMap::from([("2026-03-04".to_string(), 0.0), ("2026-03-05".to_string(), 1.0)]);
        let result = run(&req, &candles, None, None, None, Some(&daily_benchmark)).unwrap();
        assert!(result.benchmark_curve.is_none() && result.benchmark.is_none());
        assert_eq!(result.metrics.greeks.alpha, None);
        assert_eq!(result.metrics.greeks.beta, None);
        assert_eq!(result.metrics.benchmark.tracking_error, None);
        // 합성 날짜 키가 아니라 실제 봉 시각(시장 오프셋)만 곡선에 있다.
        let keys: Vec<&str> = result.equity_curve.keys().map(String::as_str).collect();
        assert_eq!(keys, ["2026-03-04T09:30:00-05:00", "2026-03-04T09:35:00-05:00", "2026-03-04T09:40:00-05:00"]);
        let json = serde_json::to_value(&result.metrics).unwrap();
        assert!(json["greeks"]["alpha"].is_null() && json["other"]["drawdown_recovery"] == 0.0, "{json}");
    }

    #[test]
    fn minute_runs_keep_an_overlapping_intraday_benchmark_and_drop_a_sparse_one() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let candles = HashMap::from([("AAPL".to_string(), vec![
            Candle::new(at("2026-03-04T14:30:00Z"), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(at("2026-03-04T14:35:00Z"), 11.0, 11.0, 11.0, 11.0, 100.0),
            Candle::new(at("2026-03-04T14:40:00Z"), 12.0, 12.0, 12.0, 12.0, 100.0),
            Candle::new(at("2026-03-04T14:45:00Z"), 11.5, 11.5, 11.5, 11.5, 100.0),
        ])]);
        let req = RunRequest {
            symbols: vec!["AAPL".into()], market: "us".into(), interval: "5m".into(), benchmark_target: Some("comp".into()),
            start_date: "2026-03-04".into(), end_date: "2026-03-04".into(), initial_capital: 1000.0, ..Default::default()
        };
        let keys = ["09:30", "09:35", "09:40", "09:45"].map(|t| format!("2026-03-04T{t}:00-05:00"));
        let bench = BTreeMap::from_iter(keys.iter().cloned().zip([0.0, 0.4, 0.9, 0.5]));
        let result = run(&req, &candles, None, None, None, Some(&bench)).unwrap();
        assert!(result.benchmark_curve.is_some(), "overlapping minute curve is kept");
        assert_eq!(result.benchmark.as_ref().map(|b| b.id), Some("comp"));
        assert_eq!(result.assumptions.benchmark_target.as_deref(), Some("comp"));
        assert!(result.metrics.greeks.beta.is_some());
        // Fewer than two shared timestamps: curve and identity go away with the metrics.
        let sparse = BTreeMap::from_iter(keys.iter().take(2).cloned().zip([0.0, 0.4]));
        let result = run(&req, &candles, None, None, None, Some(&sparse)).unwrap();
        assert!(result.benchmark_curve.is_none() && result.benchmark.is_none());
        assert_eq!(result.metrics.greeks.beta, None);
        // `auto` is not recorded, so old result JSON is unchanged.
        let auto = RunRequest { benchmark_target: Some("AUTO".into()), ..req.clone() };
        let json = serde_json::to_value(run(&auto, &candles, None, None, None, None).unwrap().assumptions).unwrap();
        assert!(json.get("benchmark_target").is_none(), "{json}");
    }

    #[test]
    fn split_and_merge_price_jumps_surface_in_result_data_warnings() {
        let start = chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let run_closes = |closes: &[f64]| {
            let candles = HashMap::from([("AAPL".to_string(), closes.iter().enumerate()
                .map(|(i, c)| Candle::new(start + i as i64 * 86_400, *c, *c, *c, *c, 100.0)).collect::<Vec<_>>())]);
            let req = RunRequest {
                symbols: vec!["AAPL".into()], market: "us".into(), interval: "1d".into(),
                start_date: "2024-01-02".into(), end_date: "2024-01-31".into(), initial_capital: 1000.0, ..Default::default()
            };
            run(&req, &candles, None, None, None, None).unwrap().data_warnings
        };
        let split = run_closes(&[100.0, 100.0, 20.0, 20.0]); // 1:5 액면분할
        assert!(split.iter().any(|w| w.contains("2024-01-04") && w.contains("0.20배") && w.contains("신뢰할 수 없습니다")), "{split:?}");
        let merge = run_closes(&[20.0, 20.0, 100.0, 100.0]); // 5:1 병합
        assert!(merge.iter().any(|w| w.contains("2024-01-04") && w.contains("5.00배") && w.contains("신뢰할 수 없습니다")), "{merge:?}");
        assert!(run_closes(&[100.0, 101.0, 102.0]).iter().all(|w| !w.contains("신뢰할 수 없습니다")));
    }

    #[test]
    fn equal_rebalance_runs_on_one_shared_cash_ledger_and_equal_static_keeps_its_sleeves() {
        let start = chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let series = |prices: &[f64]| -> Vec<Candle> {
            prices.iter().enumerate().map(|(i, p)| Candle::new(start + i as i64 * 86_400, *p, *p, *p, *p, 1e6)).collect()
        };
        let candles = HashMap::from([
            ("AAA".to_string(), series(&[100.0, 100.0, 150.0, 150.0])),
            ("BBB".to_string(), series(&[50.0, 50.0, 50.0, 50.0])),
        ]);
        let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
        let mut req = RunRequest {
            symbols: vec!["AAA".into(), "BBB".into()], market: "us".into(), interval: "1d".into(),
            start_date: "2024-01-02".into(), end_date: "2024-01-31".into(), initial_capital: 10_000.0,
            portfolio_allocation: "equal_rebalance".into(), rebalance_every_bars: Some(2), ..Default::default()
        };
        let rebalanced = run(&req, &candles, Some(&buy), None, None, None).unwrap();
        assert!(rebalanced.trades.iter().any(|t| t.reason == "REBALANCE_SELL"));
        assert!(rebalanced.trades.iter().any(|t| t.reason == "REBALANCE_BUY" && t.quantity == 24));
        // 42 AAA @150 + 124 BBB @50, no cash left.
        assert_eq!(rebalanced.final_capital, 12_500.0);
        req.portfolio_allocation = "equal_static".into();
        let fixed = run(&req, &candles, Some(&buy), None, None, None).unwrap();
        assert!(fixed.trades.iter().all(|t| !t.reason.starts_with("REBALANCE")));
        // 50 AAA @150 + 100 BBB @50: the sleeves never trade with each other.
        assert_eq!(fixed.final_capital, 12_500.0);
    }

    #[test]
    fn uncover_d1_primary_minute_context_is_explicit_and_missing_peer_is_reported() {
        let start=chrono::DateTime::parse_from_rfc3339("2024-01-02T14:30:00Z").unwrap().timestamp();
        let candles=HashMap::from([("AAPL".into(),(0..4).map(|i| Candle::new(start+i*60,100.,100.,100.,100.,100.)).collect())]);
        let req=RunRequest{market:"us".into(),symbols:vec!["AAPL".into()],start_date:"2024-01-02".into(),end_date:"2024-01-02".into(),interval:"1m".into(),initial_capital:1000.,..Default::default()};
        for (target,timeframe,available) in [("self","1m",true),("spx","1d",false)] {
            let yaml=format!("metadata:\n  name: declared comparison\nstrategy:\n  id: declared_compare\n  indicators:\n    - id: sma\n      alias: average\n      params: {{period: 2}}\n  entry:\n    conditions:\n      - indicator: average\n        operator: greater_than\n        value: 50\n        series_target: {target}\n        series_timeframe: {timeframe}\n");
            let strategy=crate::parser::parse_yaml_str(&yaml).unwrap();
            let plan=crate::graph_runtime::model::build_plan_from_strategy(&strategy,&BTreeMap::new()).unwrap().unwrap();
            let result=run(&req,&candles,None,None,Some(&plan),None).unwrap();
            if available {assert!(!result.trades.is_empty());assert!(result.data_warnings.is_empty());}
            else {assert!(result.trades.is_empty());assert_eq!(result.final_capital,1000.);assert!(result.data_warnings.iter().any(|w|w.contains("spx@1d") && w.contains("값 없이")));}
        }
    }

    #[test]
    fn uncover_d4_read_failure_reason_survives_result_and_differs_from_absence() {
        let start=chrono::DateTime::parse_from_rfc3339("2026-01-02T14:30:00Z").unwrap().timestamp();
        let candles=HashMap::from([("AAPL".into(),vec![Candle::new(start,100.,100.,100.,100.,10.)])]);
        let reason="read symbol-lifecycle.json: Permission denied (os error 13)";
        let mut req=RunRequest{market:"us".into(),symbols:vec!["AAPL".into()],start_date:"2026-01-02".into(),end_date:"2026-01-03".into(),initial_capital:1000.,..Default::default()};
        req.membership_evidence=vec![crate::master::PointInTimeMembershipEvidence{symbol:"AAPL".into(),status:"ledger_unavailable".into(),reason:reason.into(),
            generation:None,requested_start:req.start_date.clone(),requested_end:req.end_date.clone(),source:None,first_observed_date:None,last_observed_date:None,terminal_position_policy:None}];
        let result=run(&req,&candles,None,None,None,None).unwrap();
        assert_eq!(result.membership_evidence[0].reason,reason);
        assert!(result.data_warnings.iter().any(|w|w.contains("구성 이력 읽기 실패") && w.contains(reason) && w.contains("읽지 못한 채 계산")));
        req.membership_evidence[0].status="unverified".into();
        let absent=run(&req,&candles,None,None,None,None).unwrap();
        assert!(absent.data_warnings.iter().all(|w|!w.contains("읽기 실패") && !w.contains(reason)));
        assert!(absent.data_warnings.iter().any(|w|w.contains("구성에 포함되었는지 확인할 수 없습니다")));
    }

}
