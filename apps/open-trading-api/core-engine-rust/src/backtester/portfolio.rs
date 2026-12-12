use crate::graph_runtime::protection::{self, ProtectState, LedgerView, BarInput, FillSide};
use std::collections::BTreeMap;

use crate::{
    candle::Candle,
    dsl::Condition,
    graph_runtime::{
        interpreter::{
            evaluate_graph_plan_with_context, evaluate_graph_plan_with_session_context,
            GraphOrderSize,
        },
        model::{PositionSizingRule, RuntimeGraphPlan, RuntimeSeriesContext},
        state::{
            apply_graph_state_updates, seed_graph_state_defaults, sync_builtin_state_from_fill,
            sync_builtin_state_from_price,
        },
    },
    strategy::{self, Action},
    strategy_runtime_types::WatchBotStockRuntime,
};

/// 슬리피지를 얹은 뒤 **불리한 쪽 유효 틱**으로 맞춘 체결가.
///
/// 매수는 올림(더 비싸게), 매도는 내림(더 싸게). LEAN 코드젠의
/// `KRXSlippageModel` 과 같은 규칙이라 두 엔진의 체결가가 일치한다.
fn krx_fill_price(close: f64, slippage: f64, is_buy: bool, tick: f64) -> f64 {
    if close <= 0.0 {
        return close;
    }
    let raw = close * slippage;
    if is_buy {
        ((close + raw) / tick).ceil() * tick
    } else {
        (((close - raw) / tick).floor() * tick).max(tick)
    }
}

fn market_fill_price(close: f64, slippage: f64, is_buy: bool, is_us: bool, tick: f64) -> f64 {
    if !is_us {
        return krx_fill_price(close, slippage, is_buy, tick);
    }
    if close <= 0.0 {
        return close;
    }
    if is_buy {
        close * (1.0 + slippage.max(0.0))
    } else {
        (close * (1.0 - slippage.max(0.0))).max(0.0001)
    }
}

fn ledger_scale(is_us: bool) -> i64 { if is_us { 10_000 } else { 1 } }
fn ledger_price(price: f64, scale: i64) -> i64 {
    if !price.is_finite() || price <= 0.0 { 0 } else { ((price * scale as f64).round() as i64).max(1) }
}
pub(super) fn ledger_charge(gross: i64, rate: f64) -> i64 {
    use rust_decimal::{Decimal, prelude::ToPrimitive};
    // Decimal from the user-facing rate avoids flooring an integer boundary one
    // unit too low due to binary multiplication (S0-F1 fee note).
    let rate: Decimal = rate.max(0.0).to_string().parse().unwrap_or_default();
    (Decimal::from(gross) * rate).floor().to_i64().expect("fee fits ledger")
}
fn sold_cost(cost: i64, qty: i64, holding: i64) -> i64 {
    ((i128::from(cost) * i128::from(qty) * 2 + i128::from(holding)) / (2 * i128::from(holding))) as i64
}

fn episode_base_qty(row: &WatchBotStockRuntime, fallback: i64) -> i64 {
    row.graph_state
        .get("first_entry_qty")
        .and_then(|value| value.as_f64())
        .filter(|value| value.is_finite() && *value >= 1.0)
        .map(|value| value as i64)
        .unwrap_or(fallback)
}

fn resolve_sell_shares(size: GraphOrderSize, holding: i64, base: i64) -> i64 {
    match size {
        GraphOrderSize::Full => holding,
        GraphOrderSize::Fraction(f) => ((base as f64 * f).round() as i64).max(1).min(holding),
        GraphOrderSize::HoldingFraction(f) => {
            ((holding as f64 * f).round() as i64).max(1).min(holding)
        }
        GraphOrderSize::Quantity(q) => (q as i64).min(holding),
    }
}

/// 전략 기본 진입 크기를 수량으로 환산한다.
///
/// **LEAN 코드젠(`generator._generate_sizing_helper`)과 같은 공식이어야 한다.**
/// 어긋나면 같은 전략이 두 엔진에서 다른 수량을 잡고, 수익률만 다르게 나온다.
///
///   equity_pct  N  →  floor(총자산 × N/100 ÷ 주당비용)
///   cash_pct    N  →  floor(보유현금 × N/100 ÷ 주당비용)
///   fixed_cash  V  →  floor(V ÷ 주당비용)
///   fixed_qty   V  →  V
///   risk_pct    N  →  floor(총자산 × N/100 ÷ (주당비용 × 손절% / 100))
///
/// `주당비용` 은 체결가 + 수수료다(`unit_cost`). 원종가로 재면 실제로는 그
/// 금액을 못 산다.
///
/// 전부 매수 가능 수량(`affordable`)으로 상한을 둔다. 계산값이 0 이면
/// **진입하지 않는다** — 1주로 올려주면 "자본의 1%만 넣겠다"는 지시를 어기고
/// 그 이상을 넣게 된다.
fn resolve_strategy_sizing(
    rule: PositionSizingRule,
    equity: f64,
    cash: f64,
    unit_cost: f64,
    affordable: i64,
    stop_loss_pct: Option<f64>,
) -> i64 {
    if unit_cost <= 0.0 || affordable <= 0 {
        return 0;
    }
    let qty = match rule {
        PositionSizingRule::EquityPct(pct) => (equity * pct / 100.0 / unit_cost).floor(),
        PositionSizingRule::CashPct(pct) => (cash * pct / 100.0 / unit_cost).floor(),
        PositionSizingRule::FixedCash(cash) => (cash / unit_cost).floor(),
        PositionSizingRule::FixedQty(qty) => qty.floor(),
        PositionSizingRule::RiskPct(pct) => {
            // 손절이 없으면 "얼마를 잃을지"가 정의되지 않는다. 임의로 전액을
            // 넣지 않고 진입을 포기한다 — 조용히 다른 규칙으로 바꿔 넣으면
            // 사용자가 지시한 리스크와 무관한 크기가 된다.
            let Some(stop_pct) = stop_loss_pct.filter(|value| value.is_finite() && *value > 0.0)
            else {
                return 0;
            };
            let risk_per_share = unit_cost * stop_pct.clamp(0.01, 100.0) / 100.0;
            if risk_per_share < 1.0 {
                return 0;
            }
            (equity * pct.clamp(0.0, 100.0) / 100.0 / risk_per_share).floor()
        }
    };
    if !qty.is_finite() || qty < 1.0 {
        return 0;
    }
    (qty as i64).min(affordable)
}

fn resolve_buy_shares(size: GraphOrderSize, affordable: i64, base: i64, holding: i64) -> i64 {
    if affordable <= 0 {
        return 0;
    }
    match size {
        GraphOrderSize::Full => affordable,
        GraphOrderSize::Fraction(f) => ((base as f64 * f).round() as i64).max(1).min(affordable),
        GraphOrderSize::HoldingFraction(f) => {
            let basis = if holding > 0 { holding } else { base };
            ((basis as f64 * f).round() as i64).max(1).min(affordable)
        }
        GraphOrderSize::Quantity(q) => (q as i64).min(affordable),
    }
}

fn participation_cap(volume: f64, pct: Option<f64>) -> Option<i64> {
    let pct = pct.filter(|value| value.is_finite() && *value > 0.0 && *value <= 100.0)?;
    if !volume.is_finite() || volume <= 0.0 {
        return Some(0);
    }
    Some((volume * pct / 100.0).floor().max(0.0) as i64)
}

fn book_fill(
    levels: &[super::HistoricalBookLevel],
    requested: i64,
    is_buy: bool,
) -> Option<(i64, f64)> {
    if requested <= 0 {
        return None;
    }
    let mut valid = levels
        .iter()
        .filter(|level| level.price.is_finite() && level.price > 0.0 && level.quantity > 0)
        .cloned()
        .collect::<Vec<_>>();
    valid.sort_by(|left, right| {
        if is_buy {
            left.price.total_cmp(&right.price)
        } else {
            right.price.total_cmp(&left.price)
        }
    });
    let mut remaining = requested as u64;
    let mut quantity = 0_u64;
    let mut notional = 0.0;
    for level in valid {
        let take = remaining.min(level.quantity);
        quantity = quantity.saturating_add(take);
        notional += level.price * take as f64;
        remaining -= take;
        if remaining == 0 {
            break;
        }
    }
    (quantity > 0).then(|| (quantity as i64, notional / quantity as f64))
}

use super::{
    metrics::{
        candle_time_key_for_market, percent_change, round2, round4, trade_time_string_for_market,
    },
    report::TradeInfo,
    CandleInterval, RunRequest,
};

#[derive(Debug, Clone, Default)]
pub(crate) struct SymbolStats {
    pub fees: f64,
    pub turnover: f64,
    pub realized_profits: Vec<f64>,
    pub realized_profit_percents: Vec<f64>,
    pub trades: Vec<TradeInfo>,
    #[cfg(test)]
    pub trace: Vec<serde_json::Value>,
}

pub(crate) fn run_single_symbol(
    symbol: &str,
    initial_cash: f64,
    candles: &[Candle],
    buy: Option<&Condition>,
    sell: Option<&Condition>,
    graph_plan: Option<&RuntimeGraphPlan>,
    series_context: Option<&RuntimeSeriesContext>,
    session_definition: Option<&crate::session_evaluation::SessionDefinition>,
    req: &RunRequest,
    candle_interval: CandleInterval,
) -> Result<(BTreeMap<String, f64>, SymbolStats), String> {
    let feature_rows = req
        .feature_observations
        .get(symbol)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut cash = initial_cash;
    let mut position_qty = 0_i64;
    let mut position_cost = 0_i64;
    let scale = ledger_scale(req.is_us());
    let mut protect_state = ProtectState::default();
    let protect_config = graph_plan.map(|p| p.risk.protection.clone()).unwrap_or_default();
    let regimes = protect_config.regime.as_ref().map(|config| protection::bull_regime(config, &candles.iter().map(|c| c.close).collect::<Vec<_>>()));
    let daily_limit = graph_plan.and_then(|p| p.risk.max_daily_buys_per_symbol);
    let mut daily_date = String::new();
    let mut daily_buys = 0_u64;
    let mut curve = BTreeMap::new();
    let mut stats = SymbolStats::default();
    let mut last_ts = 0_i64;
    let mut row = WatchBotStockRuntime {
        code: symbol.to_string(),
        name: symbol.to_string(),
        strategy_qty: Some(0),
        ..WatchBotStockRuntime::default()
    };
    if let Some(plan) = graph_plan {
        seed_graph_state_defaults(&mut row, &plan.state_defaults);
    }
    // Restrict changed session history semantics to historical replay, preserving WTS.
    row.graph_state.insert("__historical_replay".into(), true.into());
    row.graph_state.insert("__historical_date_bars".into(), (!candle_interval.is_intraday()).into());
    let terminal_day = req
        .membership_evidence
        .iter()
        .find(|evidence| evidence.symbol == symbol)
        .filter(|evidence| {
            evidence.terminal_position_policy.as_deref() == Some("liquidate_at_last_observed_close")
        })
        .and_then(|evidence| evidence.last_observed_date.as_deref())
        .map(|day| day.replace('-', ""));

    // 워밍업 프리롤 구간의 경계. 데이터 로더가 요청 구간보다 앞선 봉을 함께
    // 실어 지표가 첫날부터 익어 있게 하는데, **매매는 요청 시작일부터**여야
    // 한다. 이 선을 안 그으면 사용자가 요청하지 않은 기간에 거래가 잡힌다.
    let signal_start_ts =
        crate::backtester::data_loader::request_start_bound_ts(req).unwrap_or(i64::MIN);

    for index in 0..candles.len() {
        let candle = candles[index];
        let close = candle.close.max(0.0);
        last_ts = candle.ts;
        let candle_day = chrono::DateTime::from_timestamp(candle.ts, 0)
            .map(|utc| {
                if candle_interval.is_intraday() && req.is_us() {
                    crate::us_session::local_naive_from_epoch(candle.ts)
                        .format("%Y%m%d")
                        .to_string()
                } else if candle_interval.is_intraday() {
                    utc.with_timezone(&crate::util::kst_offset())
                        .format("%Y%m%d")
                        .to_string()
                } else {
                    utc.format("%Y%m%d").to_string()
                }
            })
            .ok_or_else(|| format!("CANDLE_TIMESTAMP_UNSUPPORTED: {symbol} {}", candle.ts))?;
        let fill_tick = |price| -> Result<f64, String> {
            if req.is_us() { return Ok(0.0); }
            let date = format!("{}-{}-{}", &candle_day[..4], &candle_day[4..6], &candle_day[6..]);
            let instrument = req.krx_instruments.get(symbol)
                .ok_or_else(|| format!("KRX_TICK_METADATA_UNAVAILABLE: {symbol}"))?;
            super::krx_tick::tick_size(price, &date, instrument)
                .map_err(|error| error.to_string())
        };
        let candle_key = candle_time_key_for_market(candle.ts, candle_interval, req.is_us());
        let book = req
            .book_snapshots
            .get(symbol)
            .and_then(|rows| rows.get(&candle_key));
        if terminal_day
            .as_deref()
            .is_some_and(|terminal| candle_day.as_str() > terminal)
        {
            break;
        }

        // 워밍업 구간: 지표는 캔들 배열 전체로 계산되므로 여기서 할 일이 없다.
        // 시그널 평가와 주문, equity 곡선 기록만 건너뛴다.
        if candle.ts < signal_start_ts {
            continue;
        }

        let strategy_sizing = graph_plan.and_then(|plan| plan.position_sizing);
        let strategy_stop_loss_pct = graph_plan.and_then(|plan| plan.risk.stop_loss_pct);
        // 신호가 난 봉의 종가에 체결한다 — LEAN 과 같은 타이밍이다.
        //
        // 한때 "확정 종가를 보고 그 종가에 사는 건 look-ahead" 라고
        // 보고 한 봉 뒤로 미뤄봤으나, **측정 결과 교차 일치가 4/10 →
        // 2/10 으로 악화**됐다. LEAN 은 커스텀 데이터 + AlwaysOpen
        // 거래시간에서 봉 종료 시점에 `OnData` 를 받고 그 가격으로
        // 체결하므로, 이연하면 오히려 두 엔진이 갈린다.
        //
        // 국장 종가 단일가(15:20~15:30)를 쓰면 종가 체결은 실제로
        // 가능하다. 다만 확정 전에 주문해야 하므로 낙관 편향은 남는다
        // — 그건 두 엔진 공통이라 비교에는 영향이 없다.
        let history = &candles[..=index];
        // ROAD-DATA-3/LOOP-4: the availability timestamp is the only admission
        // clock. Later revisions and future news/fundamentals remain invisible.
        let settled_at = req
            .bar_settlements
            .get(&candle.ts)
            .copied()
            .map(Ok)
            .unwrap_or_else(|| super::data_loader::bar_available_at(req, candle.ts))?;
        let fundamentals = crate::backtester::point_in_time_features(feature_rows, settled_at);
        if position_qty > 0 {
            row.strategy_peak_price = Some(
                row.strategy_peak_price
                    .map(|value| value.max(close))
                    .unwrap_or(close),
            );
            row.strategy_trough_price = Some(
                row.strategy_trough_price
                    .map(|value| value.min(close))
                    .unwrap_or(close),
            );
            sync_builtin_state_from_price(&mut row, Some(close));
            // `equity_pct` 손절의 분모. 매 봉 갱신해야 계좌가 커지면
            // 허용 손실액도 같이 커진다.
            crate::graph_runtime::state::sync_account_equity(
                &mut row,
                Some(cash + position_qty as f64 * close),
            );
        } else {
            sync_builtin_state_from_price(&mut row, None);
        }
        let submission_date = super::data_loader::bar_trading_date(req, candle.ts)?;
        if submission_date != daily_date { daily_date = submission_date; daily_buys = 0; }
        let regime = regimes.as_ref().map(|r| r[index]);
        let bull = regime.and_then(|r| r.bull);
        let protect_outcome = protection::on_bar(&protect_config, &mut protect_state,
            LedgerView { qty: position_qty, cost: position_cost, scale },
            BarInput { ts: candle.ts, settled_at, close, bull });
        #[cfg(not(test))]
        let _ = &protect_outcome;
        #[cfg(test)]
        let raw_signal = raw_strategy_signal(graph_plan, &row, history, series_context, &fundamentals);
        #[cfg(test)]
        let trades_before = stats.trades.len();
        let mut blocked = None::<&str>;
        let mut graph_post_fill_state_updates = BTreeMap::new();
        let mut graph_size = GraphOrderSize::Full;
        let mut graph_position_adjustment = false;
        // U8: domestic stored minutes use interval-end labels; US minutes use
        // interval-start labels. Both clocks use the bar end, without calendar proof.
        let local_minutes = session_definition
            .and_then(|definition| definition.local_minutes(settled_at).ok());
        let priority_exit = graph_plan.and_then(|plan|
            plan.risk.policy.priority_exit(position_qty, close, local_minutes));
        let protection_exit = protect_state.latch_reason.filter(|_| protect_state.latched && position_qty > 0).map(|r| r.as_str());
        let forced_reason = priority_exit.or(protection_exit);
        let mut signal = if let Some(reason) = forced_reason {
            strategy::SignalResult { code:symbol.into(), name:symbol.into(), action:Action::Sell, strength:-1.0, reason:reason.into() }
        } else if let Some(plan) = graph_plan {
            let context = session_definition.and_then(|definition| {
                // Intraday: the real bar settlement is the evaluation clock, so
                // a boundary fires only on the bar that actually reaches it.
                // Daily+: one bar per day cannot separate open from close, so
                // the day is evaluated at its close with a grace that still
                // covers the same day's open boundary.
                let (trading_date, evaluation_at, grace, started_at) = if let CandleInterval::Minute(n) = candle_interval {
                    let bar_seconds = i64::from(n) * 60;
                    (
                        definition.trading_date(candle.ts).ok()?,
                        settled_at,
                        bar_seconds,
                        candles.first().map(|row| row.ts).unwrap_or(candle.ts).min(candle.ts).saturating_sub(86_400),
                    )
                } else {
                    let date = chrono::DateTime::from_timestamp(candle.ts, 0)?.date_naive();
                    let open = definition.boundary_epoch(date, crate::session_evaluation::BoundaryKind::Open).ok()?;
                    let close = definition.boundary_epoch(date, crate::session_evaluation::BoundaryKind::Close).ok()?;
                    (date, close + 60, close + 60 - open, candles.first().map(|row| row.ts).unwrap_or(open - 1).min(open - 1))
                };
                Some(
                    crate::session_evaluation::SessionEvaluationContext::injected(
                        (*definition).clone(),
                        trading_date,
                        crate::session_evaluation::SessionCalendarState::KnownOpen { axes: vec![] },
                        evaluation_at,
                        started_at,
                        Some(crate::session_evaluation::BoundaryEvidence {
                            axis: definition.axis.clone(),
                            completed_at: evaluation_at,
                            available_at: evaluation_at,
                            source: "backtest_bar_settlement".to_string(),
                        }),
                    )
                    .with_grace_seconds(grace)
                    .scoped(&req.strategy_id, symbol),
                )
            });
            let graph_signal = if let Some(context) = context.as_ref() {
                evaluate_graph_plan_with_session_context(
                    plan,
                    &row,
                    history,
                    series_context,
                    &fundamentals,
                    context,
                )
            } else {
                // Private unit callers predating N2 have no wire request to
                // validate. The HTTP product path rejects an absent session.
                evaluate_graph_plan_with_context(plan, &row, history, series_context, &fundamentals)
            }
            .unwrap_or_else(|err| {
                crate::graph_runtime::interpreter::RuntimeGraphSignal {
                    action: Action::Hold,
                    size: GraphOrderSize::Full,
                    position_adjustment: false,
                    reason: format!("graph runtime error: {err}"),
                    immediate_state_updates: BTreeMap::new(),
                    post_fill_state_updates: BTreeMap::new(),
                }
            });
            if !graph_signal.immediate_state_updates.is_empty() {
                apply_graph_state_updates(&mut row, &graph_signal.immediate_state_updates);
            }
            graph_post_fill_state_updates = graph_signal.post_fill_state_updates;
            graph_size = graph_signal.size;
            graph_position_adjustment = graph_signal.position_adjustment;
            let action = graph_signal.action.clone();
            strategy::SignalResult {
                code: symbol.to_string(),
                name: symbol.to_string(),
                action: action.clone(),
                strength: match action {
                    Action::Buy => 1.0,
                    Action::Sell => -1.0,
                    Action::Hold => 0.0,
                },
                reason: graph_signal.reason,
            }
        } else {
            strategy::evaluate(symbol, history, buy, sell)
        };
        let full_risk_exit = matches!(signal.reason.as_str(), "STOP_LOSS" | "BREAK_EVEN" | "TIME_STOP");
        if full_risk_exit { graph_size = GraphOrderSize::Full; }
        // Ordinary graph exits honor the WTS job auto_sell gate. The official
        // terminal-position policy below remains an independent forced event.
        if priority_exit.is_none() && protection_exit.is_none() && matches!(signal.action, Action::Sell) && graph_plan.is_some_and(|p| !p.risk.policy.auto_sell) {
            signal.action = Action::Hold;
        }
        if matches!(signal.action, Action::Buy) && graph_plan.is_some_and(|plan| {
            (plan.risk.policy.entry_after.is_some() || plan.risk.policy.entry_before.is_some())
                && local_minutes.is_none_or(|minutes| !plan.risk.policy.entry_open(minutes))
        }) {
            signal.action = Action::Hold;
        }
        // ROAD-BT-5: an official terminal observation plus absence from the
        // current LS master is an explicit portfolio event.  Never carry the
        // stale last price beyond that day; liquidate an existing position and
        // refuse a fresh same-day entry.  Ordinary backtests still preserve the
        // legacy "open position stays valued" contract at the requested end.
        if terminal_day.as_deref() == Some(candle_day.as_str()) {
            signal.action = if position_qty > 0 {
                Action::Sell
            } else {
                Action::Hold
            };
            graph_size = GraphOrderSize::Full;
            graph_position_adjustment = false;
        }

        if matches!(signal.action, Action::Buy) {
            if protect_state.latched { signal.action = Action::Hold; }
            else if daily_limit.is_some_and(|limit| daily_buys >= limit) {
                signal.action = Action::Hold;
                blocked = Some("DAILY_BUY_LIMIT");
            }
        }
        match signal.action {
            // A `Full` buy only opens a flat position (legacy semantics). A
            // fractional/absolute buy is a `scale_in` and may add to an open one.
            Action::Buy if close > 0.0 && (position_qty == 0 || graph_position_adjustment) => {
                // 체결가는 호가 단위에 맞아떨어져야 한다. 수량 계산도
                // 원종가가 아니라 실제 체결가 기준이어야 자금이 맞는다.
                let reference_price = if req.fill_model == "order_book" {
                    book.and_then(|snapshot| {
                        book_fill(&snapshot.asks, 1, true).map(|(_, price)| price)
                    })
                    .unwrap_or(0.0)
                } else {
                    market_fill_price(close, req.slippage, true, req.is_us(), fill_tick(close)?)
                };
                let fill = ledger_price(reference_price, scale) as f64 / scale as f64;
                let unit_cost = fill * (1.0 + req.commission_rate_for(symbol)?);
                let affordable = if unit_cost > 0.0 {
                    (cash / unit_cost).floor() as i64
                } else {
                    0
                };
                let base = episode_base_qty(&row, affordable);
                // 단계별 사이징(scale_in/scale_out)이 있으면 그쪽이 더
                // 구체적이라 우선한다. 없을 때만 전략 기본값을 쓴다.
                let mut qty = if graph_size == GraphOrderSize::Full {
                    match strategy_sizing {
                        Some(rule) => {
                            let equity = cash + position_qty as f64 * close;
                            resolve_strategy_sizing(
                                rule,
                                equity,
                                cash,
                                unit_cost,
                                affordable,
                                strategy_stop_loss_pct,
                            )
                        }
                        None => resolve_buy_shares(graph_size, affordable, base, position_qty),
                    }
                } else {
                    resolve_buy_shares(graph_size, affordable, base, position_qty)
                };
                if let Some(cap) = graph_plan.and_then(|p| p.risk.policy.max_position_size) {
                    let equity = cash + position_qty as f64 * close;
                    let remaining = (equity * cap - position_qty as f64 * close).max(0.0);
                    qty = qty.min((remaining / unit_cost).floor().max(0.0) as i64);
                }
                if let Some(cap) =
                    participation_cap(candle.volume, req.max_volume_participation_pct)
                {
                    qty = qty.min(cap);
                }
                if req.fill_model == "order_book" {
                    match book.and_then(|snapshot| book_fill(&snapshot.asks, qty, true)) {
                        Some((book_qty, book_vwap)) => {
                            qty = qty.min(book_qty);
                            // Use the actual depth-weighted price. The book is
                            // already executable liquidity; candle slippage is
                            // not layered on top a second time.
                            if qty > 0 {
                                let fill = ledger_price(book_vwap, scale) as f64 / scale as f64;
                                let gross_units = ledger_price(fill, scale) * qty;
                    let gross = gross_units as f64 / scale as f64;
                                let fee_units = ledger_charge(gross_units, req.commission_rate_for(symbol)?);
                                let fee = fee_units as f64 / scale as f64;
                                let total = (gross_units + fee_units) as f64 / scale as f64;
                                if total <= cash {
                                    cash -= total;
                                    let previous_qty = row.strategy_qty.unwrap_or_default();
                                    position_qty += qty;
                                    position_cost += gross_units + fee_units;
                                    daily_buys += 1;
                                    if protect_config.enabled() { protection::on_fill(&mut protect_state, FillSide::Buy, position_qty, fill, previous_qty == 0); }
                                    row.strategy_qty = Some(position_qty as u64);
                                    row.strategy_cost_amount =
                                        Some(position_cost as u64);
                                    row.strategy_avg_entry_price =
                                        Some(position_cost as f64 / (position_qty as f64 * scale as f64));
                                    sync_builtin_state_from_fill(
                                        &mut row,
                                        crate::strategy_runtime_types::Side::Buy,
                                        previous_qty,
                                        close,
                                    );
                                    apply_graph_state_updates(
                                        &mut row,
                                        &graph_post_fill_state_updates,
                                    );
                                    stats.fees += fee;
                                    stats.turnover += gross;
                                    stats.trades.push(TradeInfo {
                        reason: signal.reason.clone(),
                                        symbol: symbol.to_string(),
                                        direction: "Buy".to_string(),
                                        fee: round2(fee),
                                        quantity: qty,
                                        price: round4(fill),
                                        time: trade_time_string_for_market(
                                            candle.ts,
                                            candle_interval,
                                            req.is_us(),
                                        ),
                                        profit: None,
                                        profit_percent: None,
                                    });
                                }
                            }
                        }
                        None => qty = 0,
                    }
                }
                if qty > 0 && req.fill_model != "order_book" {
                    // 슬리피지는 체결가에 이미 반영됐다 — 여기서 또 빼면 이중 계상이다.
                    let gross_units = ledger_price(fill, scale) * qty;
                    let gross = gross_units as f64 / scale as f64;
                    // 수수료는 **원 미만 절사** — KRX 실무와 같다. 소수를
                    // 남기면 f64(Rust)와 decimal(LEAN)의 반올림 잔차가
                    // 거래마다 쌓여, 수백 거래 뒤 `floor(현금 ÷ 주당비용)`
                    // 경계에서 1주가 갈렸다(619거래 중 4건 실측). 절사하면
                    // 현금이 정수로 유지되어 잔차가 원천적으로 없다.
                    let fee_units = ledger_charge(gross_units, req.commission_rate_for(symbol)?);
                    let fee = fee_units as f64 / scale as f64;
                    let total = (gross_units + fee_units) as f64 / scale as f64;
                    cash -= total;
                    let previous_qty = row.strategy_qty.unwrap_or_default();
                    position_qty += qty;
                    position_cost += gross_units + fee_units;
                                    daily_buys += 1;
                                    if protect_config.enabled() { protection::on_fill(&mut protect_state, FillSide::Buy, position_qty, fill, previous_qty == 0); }
                    row.strategy_qty = Some(position_qty as u64);
                    row.strategy_cost_amount = Some(position_cost as u64);
                    row.strategy_avg_entry_price = Some(position_cost as f64 / (position_qty as f64 * scale as f64));
                    row.strategy_peak_price = Some(
                        row.strategy_peak_price
                            .map(|value| value.max(close))
                            .unwrap_or(close),
                    );
                    row.strategy_trough_price = Some(
                        row.strategy_trough_price
                            .map(|value| value.min(close))
                            .unwrap_or(close),
                    );
                    sync_builtin_state_from_fill(
                        &mut row,
                        crate::strategy_runtime_types::Side::Buy,
                        previous_qty,
                        close,
                    );
                    apply_graph_state_updates(&mut row, &graph_post_fill_state_updates);
                    stats.fees += fee;
                    stats.turnover += gross;
                    stats.trades.push(TradeInfo {
                        reason: signal.reason.clone(),
                        symbol: symbol.to_string(),
                        direction: "Buy".to_string(),
                                        fee: round2(fee),
                        quantity: qty,
                        // 원종가가 아니라 **실제 체결가**를 남긴다 — 종가를 적으면
                        // 거래 내역만 보고는 슬리피지가 반영됐는지 알 수 없다.
                        price: round4(fill),
                        time: trade_time_string_for_market(candle.ts, candle_interval, req.is_us()),
                        profit: None,
                        profit_percent: None,
                    });
                }
            }
            Action::Sell if position_qty > 0 && close > 0.0 => {
                let base = episode_base_qty(&row, position_qty);
                let mut qty = resolve_sell_shares(graph_size, position_qty, base);
                if forced_reason.is_none() && !full_risk_exit { qty = protection::bull_sell_qty(&protect_config, bull, position_qty, qty); }
                if let Some(cap) =
                    participation_cap(candle.volume, req.max_volume_participation_pct)
                {
                    qty = qty.min(cap);
                }
                let mut book_vwap = None;
                if req.fill_model == "order_book" {
                    match book.and_then(|snapshot| book_fill(&snapshot.bids, qty, false)) {
                        Some((book_qty, price)) => {
                            qty = qty.min(book_qty);
                            book_vwap = Some(price);
                        }
                        None => qty = 0,
                    }
                }
                if qty > 0 {
                    // Priority exits use the current completed-bar close; an
                    // ordinary stop's earlier opening gap cannot price them.
                    let stop_reference = graph_plan
                        .filter(|_| priority_exit.is_none())
                        .and_then(|plan| plan.risk.stop_loss_pct)
                        .filter(|pct| pct.is_finite() && *pct > 0.0)
                        .and_then(|pct| {
                            row.strategy_avg_entry_price
                                .map(|entry| entry * (1.0 - pct / 100.0))
                        })
                        .filter(|stop| {
                            candle.open.is_finite() && candle.open > 0.0 && candle.open < *stop
                        })
                        .map(|_| candle.open)
                        .unwrap_or(close);
                    let sell_tick = fill_tick(stop_reference)?;
                    let fill = book_vwap.unwrap_or_else(|| {
                        market_fill_price(stop_reference, req.slippage, false, req.is_us(), sell_tick)
                    });
                    let fill = ledger_price(fill, scale) as f64 / scale as f64;
                    let gross_units = ledger_price(fill, scale) * qty;
                    let gross = gross_units as f64 / scale as f64;
                    // 수수료·거래세 **각각** 원 미만 절사(KRX 실무). 매도세는 종목의
                    // 체결일 기간표(ETF·ETN 0), 미장은 거래세 대신 SEC·TAF(센트 올림).
                    let fee_units = ledger_charge(gross_units, req.commission_rate_for(symbol)?);
                    let trading_date = format!("{}-{}-{}", &candle_day[..4], &candle_day[4..6], &candle_day[6..]);
                    let tax_units = req.sell_charge_units(symbol, &trading_date, gross_units, qty, scale)?;
                    let fee = fee_units as f64 / scale as f64;
                    let tax = tax_units as f64 / scale as f64;
                    let net_units = gross_units - fee_units - tax_units;
                    let net = net_units as f64 / scale as f64;
                    cash += net;
                    // Cost basis of the portion being sold, proportional to holding.
                    let cost_units_sold = sold_cost(position_cost, qty, position_qty);
                    let cost_basis_sold = cost_units_sold as f64 / scale as f64;
                    let profit = (net_units - cost_units_sold) as f64 / scale as f64;
                    let profit_percent = percent_change(cost_basis_sold, net);
                    let previous_qty = row.strategy_qty.unwrap_or_default();
                    stats.fees += fee + tax;
                    stats.turnover += gross;
                    stats.realized_profits.push(profit);
                    stats.realized_profit_percents.push(profit_percent);
                    stats.trades.push(TradeInfo {
                        reason: signal.reason.clone(),
                        symbol: symbol.to_string(),
                        direction: "Sell".to_string(),
                        fee: round2(fee + tax),
                        quantity: qty,
                        price: round4(fill),
                        time: trade_time_string_for_market(candle.ts, candle_interval, req.is_us()),
                        profit: Some(round2(profit)),
                        profit_percent: Some(round2(profit_percent)),
                    });
                    if qty < position_qty && graph_post_fill_state_updates.get("entry_time").is_some_and(serde_json::Value::is_null) {
                        graph_post_fill_state_updates.remove("entry_time");
                    }
                    position_qty -= qty;
                    position_cost -= cost_units_sold;
                    if protect_config.enabled() { protection::on_fill(&mut protect_state, FillSide::Sell, position_qty, fill, false); }
                    protection::settle_latch(&mut protect_state, position_qty, 0);
                    if position_qty == 0 {
                        position_cost = 0;
                        row.strategy_qty = Some(0);
                        row.strategy_cost_amount = Some(0);
                        row.strategy_avg_entry_price = None;
                        row.strategy_peak_price = None;
                        row.strategy_trough_price = None;
                    } else {
                        row.strategy_qty = Some(position_qty as u64);
                        row.strategy_cost_amount = Some(position_cost as u64);
                        row.strategy_avg_entry_price = Some(position_cost as f64 / (position_qty as f64 * scale as f64));
                    }
                    sync_builtin_state_from_fill(
                        &mut row,
                        crate::strategy_runtime_types::Side::Sell,
                        previous_qty,
                        close,
                    );
                    apply_graph_state_updates(&mut row, &graph_post_fill_state_updates);
                }
            }
            _ => {}
        }
        #[cfg(test)]
        {
            use serde_json::json;
            let order = stats.trades.get(trades_before).map(|trade| {
                let reason = if forced_reason.is_some() || full_risk_exit { trade.reason.as_str() }
                    else if trade.direction == "Buy" { if graph_position_adjustment { "SCALE_IN" } else { "ENTRY" } }
                    else if graph_position_adjustment { "SCALE_OUT" } else { "GENERAL_SELL" };
                json!({"side": if trade.direction == "Buy" {"BUY"} else {"SELL"}, "qty":trade.quantity, "reason":reason})
            });
            let mut trace = json!({"bar":index,"ts":candle.ts,"close":close,
                "bull": if protect_config.regime.is_none() { serde_json::Value::Null } else { bull.map_or(json!("not_ready"), |b| json!(b)) },
                "protect":{"peak":protect_outcome.peak,"trail_armed":protect_outcome.trail_armed,"protect_armed":protect_outcome.protect_armed,
                    "trail_line":protect_outcome.trail_line,"protect_line":protect_outcome.protect_line,"L":protect_outcome.exit_level,
                    "L_source":protect_outcome.exit_level_source,"latched":protect_outcome.latched},
                "signal":raw_signal,"order":order,"blocked":blocked,
                "after":{"qty":position_qty,"cost":position_cost,"avg":LedgerView{qty:position_qty,cost:position_cost,scale}.average(),"protect_peak":protect_state.peak},
                "daily_buys": daily_limit.map(|_| daily_buys)});
            if let Some(regime) = regime {
                trace["regime_inputs"] = json!({"rsi":regime.rsi,"rsi_min_lookback":regime.rsi_min_lookback,"ema":regime.ema});
            }
            stats.trace.push(trace);
        }
        #[cfg(not(test))]
        let _ = blocked;
        let equity = cash + position_qty as f64 * close;
        curve.insert(
            candle_time_key_for_market(candle.ts, candle_interval, req.is_us()),
            equity,
        );
    }

    // 기간 종료 시 잔여 포지션은 **청산하지 않는다.**
    //
    // 종전에는 마지막 종가로 강제 청산해 거래 내역에 가짜 매도를 남기고
    // 거래세까지 물렸다. 실제로 일어나지 않은 거래이고, LEAN 은 포지션을 들고
    // 끝내며 평가금액으로만 반영한다 — 그래서 같은 전략인데 Rust 만 거래가
    // 한 건 더 잡혀 두 엔진 비교가 막혔다.
    //
    // 위 루프가 봉마다 `cash + 잔여수량 × 종가` 를 곡선에 넣으므로 미청산
    // 포지션의 평가금액은 이미 `final_capital` 에 들어 있다. 여기서 곡선
    // 마지막 값을 `cash` 로 덮어쓰던 것도 함께 없앤다.
    let _ = last_ts;

    Ok((curve, stats))
}

#[cfg(test)]
mod fill_price_tests {
    use super::*;
    use chrono::TimeZone;

    fn session_trigger_plan(trigger: &str) -> RuntimeGraphPlan {
        crate::graph_runtime::model::build_plan(
            trigger.to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            vec![
                crate::graph_runtime::model::RuntimeGraphNode {
                    id: "trigger".into(),
                    kind: "trigger".into(),
                    title: trigger.into(),
                    data: serde_json::Map::from_iter([(
                        "trigger".into(),
                        serde_json::Value::String(trigger.into()),
                    )]),
                },
                crate::graph_runtime::model::RuntimeGraphNode {
                    id: "buy".into(),
                    kind: "action".into(),
                    title: "buy".into(),
                    data: serde_json::Map::from_iter([(
                        "action".into(),
                        serde_json::Value::String("buy".into()),
                    )]),
                },
            ],
            vec![crate::graph_runtime::model::RuntimeGraphEdge {
                source: "trigger".into(),
                target: "buy".into(),
                branch: None,
            }],
        )
        .unwrap()
    }

    #[test]
    fn n2_backtest_boundary_clock_is_independent_of_daily_and_240m_signal_timestamps() {
        let kst_open = chrono_tz::Asia::Seoul
            .with_ymd_and_hms(2026, 9, 4, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        let daily_stamp = chrono::NaiveDate::from_ymd_opt(2026, 9, 4)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let request = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "n2-boundary".into(),
            strategy_name: "n2-boundary".into(),
            market: "kr".into(),
            session: Some("J".into()),
            venue: Some("krx".into()),
            initial_capital: 1_000_000.0,
            ..RunRequest::default()
        };
        let kst_close = kst_open + (15 * 60 + 30 - 9 * 60) * 60;
        let session = crate::session_evaluation::SessionContracts::load().unwrap()
            .session("J").unwrap().clone();
        let run = |interval: CandleInterval, label: &str, stamps: &[i64], trigger: &str| {
            let candles: Vec<_> = stamps
                .iter()
                .map(|stamp| Candle::new(*stamp, 100.0, 100.0, 100.0, 100.0, 10_000.0))
                .collect();
            let request = RunRequest { interval: label.into(), ..request.clone() };
            run_single_symbol(
                "005930", request.initial_capital, &candles, None, None,
                Some(&session_trigger_plan(trigger)), None, Some(&session), &request, interval,
            ).unwrap().1.trades.len()
        };
        for trigger in ["session_open", "session_close"] {
            assert_eq!(run(CandleInterval::Daily, "1d", &[daily_stamp], trigger), 1, "1d/{trigger}");
        }
        // Domestic minute labels are bar-end labels: the 09:00-labelled 240m bar
        // settles at the open, the 15:30-labelled one at the close. The close
        // trigger must not fire on the opening bar (old `boundary + 60` fake).
        assert_eq!(run(CandleInterval::Minute(240), "240m", &[kst_open], "session_open"), 1);
        assert_eq!(run(CandleInterval::Minute(240), "240m", &[kst_open], "session_close"), 0);
        assert_eq!(run(CandleInterval::Minute(240), "240m", &[kst_open, kst_open + 4 * 3600], "session_close"), 0);
        assert_eq!(run(CandleInterval::Minute(240), "240m", &[kst_open, kst_open + 4 * 3600, kst_close], "session_close"), 1);
    }

    fn two_trigger_plan(open: Option<&str>, close: Option<&str>) -> RuntimeGraphPlan {
        use crate::graph_runtime::model::{RuntimeGraphEdge, RuntimeGraphNode};
        let node = |id: &str, kind: &str, key: &str, value: &str| RuntimeGraphNode {
            id: id.into(), kind: kind.into(), title: id.into(),
            data: serde_json::Map::from_iter([(key.into(), serde_json::Value::String(value.into()))]),
        };
        // Exits are deliberately not gated by session triggers; two *entry*
        // actions (buy, then scale_in) prove each trigger fires on its own bar.
        let mut nodes = vec![node("buy", "action", "action", "buy"), node("scale", "action", "action", "scale_in")];
        for n in nodes.iter_mut() {
            n.data.insert("size_mode".into(), "fraction".into());
            n.data.insert("size_value".into(), serde_json::Value::from(0.4));
        }
        let mut edges = vec![];
        for (id, trigger, field, hhmm, action) in [
            ("t_open", "session_open", "open", open, "buy"),
            ("t_close", "session_close", "close", close, "scale"),
        ] {
            let mut trigger_node = node(id, "trigger", "trigger", trigger);
            if let Some(value) = hhmm {
                trigger_node.data.insert(field.into(), serde_json::Value::String(value.into()));
            }
            nodes.push(trigger_node);
            edges.push(RuntimeGraphEdge { source: id.into(), target: action.into(), branch: None });
        }
        let entrypoints = vec![
            crate::graph_runtime::model::RuntimeGraphEntrypoint { id: "t_open".into(), trigger: "session_open".into() },
            crate::graph_runtime::model::RuntimeGraphEntrypoint { id: "t_close".into(), trigger: "session_close".into() },
        ];
        crate::graph_runtime::model::build_plan_with_entrypoints(
            "session_open".into(), entrypoints, BTreeMap::new(), BTreeMap::new(), Default::default(), nodes, edges,
        ).unwrap()
    }

    /// Trades after feeding the first `k` bars of `stamps`, as "B" letters.
    fn minute_trades(market: &str, session: &str, interval: &str, stamps: &[i64], plan: &RuntimeGraphPlan) -> String {
        let candles: Vec<_> = stamps
            .iter()
            .map(|stamp| Candle::new(*stamp, 100.0, 100.0, 100.0, 100.0, 10_000.0))
            .collect();
        let request = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "n2-boundary".into(), strategy_name: "n2-boundary".into(),
            market: market.into(), session: Some(session.into()), interval: interval.into(),
            venue: Some(if market == "kr" { "krx" } else { "regular" }.into()),
            initial_capital: 1_000_000.0, ..RunRequest::default()
        };
        let symbol = if market == "kr" { "005930" } else { "AAPL" };
        let interval = request.candle_interval().unwrap();
        let session_definition = crate::session_evaluation::SessionContracts::load().unwrap()
            .session(session).unwrap().clone();
        let (_, stats) = run_single_symbol(symbol, request.initial_capital, &candles, None, None, Some(plan), None, Some(&session_definition), &request, interval).unwrap();
        stats.trades.iter().map(|t| if t.direction == "Buy" { 'B' } else { 'S' }).collect()
    }

    fn assert_boundary_progression(market: &str, session: &str, interval: &str, stamps: &[i64], plan: &RuntimeGraphPlan, expected: &[&str]) {
        for (k, want) in expected.iter().enumerate() {
            assert_eq!(&minute_trades(market, session, interval, &stamps[..=k], plan), want, "{market}/{session} bar#{k}");
        }
    }

    #[test]
    fn bt25_domestic_open_and_close_fire_on_their_own_bars_only() {
        let kst = |h, m| chrono_tz::Asia::Seoul.with_ymd_and_hms(2026, 9, 4, h, m, 0).single().unwrap().timestamp();
        let plan = two_trigger_plan(None, None);
        // J 09:00-15:30: close never fires on/after the opening bar.
        assert_boundary_progression("kr", "J", "5m",
            &[kst(9, 5), kst(12, 0), kst(15, 25), kst(15, 30)], &plan, &["B", "B", "B", "BB"]);
        // NX 08:00-20:00.
        assert_boundary_progression("kr", "NX", "5m",
            &[kst(8, 5), kst(12, 0), kst(19, 55), kst(20, 0)], &plan, &["B", "B", "B", "BB"]);
        // Close-only strategy must stay silent until the close bar.
        assert_boundary_progression("kr", "J", "5m",
            &[kst(9, 5), kst(12, 0), kst(15, 25), kst(15, 30)], &session_trigger_plan("session_close"), &["", "", "", "B"]);
    }

    #[test]
    fn bt25_custom_hhmm_overrides_fire_only_when_reached() {
        let kst = |h, m| chrono_tz::Asia::Seoul.with_ymd_and_hms(2026, 9, 4, h, m, 0).single().unwrap().timestamp();
        let plan = two_trigger_plan(Some("10:00"), Some("14:50"));
        assert_boundary_progression("kr", "J", "5m",
            &[kst(9, 5), kst(9, 55), kst(10, 0), kst(14, 45), kst(14, 50)], &plan, &["", "", "B", "B", "BB"]);
    }

    #[test]
    fn bt25_us_selected_sessions_follow_est_and_edt_boundaries() {
        let plan = two_trigger_plan(None, None);
        // (session, [(day offset from Monday, h, m) of 5m bar START labels])
        let cases: [(&str, [(u32, u32, u32); 4]); 4] = [
            ("premarket", [(0, 4, 0), (0, 8, 0), (0, 9, 20), (0, 9, 25)]),
            ("regular", [(0, 9, 30), (0, 12, 0), (0, 15, 50), (0, 15, 55)]),
            ("after", [(0, 16, 0), (0, 18, 0), (0, 19, 50), (0, 19, 55)]),
            ("daytime", [(0, 20, 0), (0, 23, 0), (1, 3, 50), (1, 3, 55)]),
        ];
        // Winter (EST, Mon 2026-01-12) and summer (EDT, Mon 2026-07-13).
        for (year_month_day, utc_open_hour) in [((2026, 1, 12), 14), ((2026, 7, 13), 13)] {
            let regular_open = chrono_tz::America::New_York
                .with_ymd_and_hms(year_month_day.0, year_month_day.1, year_month_day.2, 9, 30, 0)
                .single().unwrap().timestamp();
            assert_eq!(regular_open % 86_400, i64::from(utc_open_hour) * 3600 + 30 * 60, "{year_month_day:?}");
            for (session, bars) in cases {
                let stamps: Vec<i64> = bars.iter().map(|(day, h, m)| {
                    chrono_tz::America::New_York
                        .with_ymd_and_hms(year_month_day.0, year_month_day.1, year_month_day.2 + day, *h, *m, 0)
                        .single().unwrap().timestamp()
                }).collect();
                assert_boundary_progression("us", session, "5m", &stamps, &plan, &["B", "B", "B", "BB"]);
            }
        }
    }

    /// 국장은 호가 단위로만 체결된다. 비율 슬리피지만 적용하면 존재하지 않는
    /// 가격에 체결한 셈이 되어 백테스트가 실제보다 유리해진다.
    /// 값은 LEAN 코드젠 `KRXSlippageModel` 과 같은 규칙이어야 한다.
    #[test]
    fn krx_fill_price_aligns_to_tick_unfavorably() {
        // 172,200 × 0.1% = 172.2 → 172,372.2 → 500단위 올림 → 172,500
        assert_eq!(krx_fill_price(172_200.0, 0.001, true, 500.0), 172_500.0);
        // 191,600 − 191.6 = 191,408.4 → 500단위 내림 → 191,000
        assert_eq!(krx_fill_price(191_600.0, 0.001, false, 500.0), 191_000.0);
        // 매수는 항상 종가 이상, 매도는 항상 종가 이하 — 유리해지면 안 된다.
        for close in [
            900.0, 4_800.0, 9_900.0, 49_500.0, 99_000.0, 480_000.0, 900_000.0,
        ] {
            assert!(krx_fill_price(close, 0.001, true, 5.0) >= close, "buy {close}");
            assert!(krx_fill_price(close, 0.001, false, 5.0) <= close, "sell {close}");
        }
    }



    #[test]
    fn volume_participation_is_a_hard_fill_cap() {
        assert_eq!(participation_cap(1_000.0, Some(10.0)), Some(100));
        assert_eq!(participation_cap(3.0, Some(10.0)), Some(0));
        assert_eq!(participation_cap(0.0, Some(10.0)), Some(0));
        assert_eq!(participation_cap(1_000.0, None), None);
        assert_eq!(participation_cap(1_000.0, Some(101.0)), None);
    }

    #[test]
    fn book_fill_walks_depth_deterministically_and_never_invents_liquidity() {
        let levels = vec![
            super::super::HistoricalBookLevel {
                price: 101.0,
                quantity: 2,
            },
            super::super::HistoricalBookLevel {
                price: 100.0,
                quantity: 1,
            },
        ];
        let (quantity, vwap) = book_fill(&levels, 5, true).unwrap();
        assert_eq!(quantity, 3);
        assert!((vwap - (302.0 / 3.0)).abs() < 1e-9);
        assert!(book_fill(&[], 1, true).is_none());
        let (sell_quantity, sell_vwap) = book_fill(&levels, 2, false).unwrap();
        assert_eq!(sell_quantity, 2);
        assert_eq!(sell_vwap, 101.0);
    }
}

#[cfg(test)]
fn raw_strategy_signal(plan: Option<&RuntimeGraphPlan>, row: &WatchBotStockRuntime, history: &[Candle], series: Option<&RuntimeSeriesContext>, fundamentals: &BTreeMap<String,f64>) -> Option<&'static str> {
    let mut plan = plan?.clone();
    plan.nodes.retain(|id, _| !matches!(id.as_str(), "risk_stop_loss" | "risk_take_profit" | "risk_trailing_stop" | "risk_break_even"));
    let signal = evaluate_graph_plan_with_context(&plan, row, history, series, fundamentals).ok()?;
    match signal.action {
        Action::Buy => Some(if signal.position_adjustment { "SCALE_IN" } else { "ENTRY" }),
        Action::Sell => Some(if signal.position_adjustment { "SCALE_OUT" } else { "EXIT" }),
        Action::Hold => None,
    }
}


#[cfg(test)]
mod availability_tests {
    use super::*;

    #[test]
    fn bt1_daily_feature_cursor_includes_only_the_revision_available_at_close() {
        let source = r#"
version: "1.2"
metadata: {name: Close features}
strategy:
  id: close_features
  entry:
    conditions:
      - {indicator: fund.roe, operator: greater_than, value: 5}
"#;
        let doc = crate::parser::parse_yaml_str(source).unwrap();
        let plan = crate::graph_runtime::model::build_plan_from_strategy(&doc, &Default::default())
            .unwrap().unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2025, 7, 31).unwrap();
        let midnight = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let close = midnight + 20 * 3600;
        let snapshot = |value, available_at| crate::backtester::HistoricalFeatureObservation {
            field: "roe".into(), value, source: "synthetic".into(), published_at: midnight, available_at,
        };
        let req = RunRequest {
            market: "us".into(), start_date: date.to_string(), end_date: date.to_string(), interval: "1d".into(),
            feature_observations: BTreeMap::from([("AAPL".into(), vec![
                snapshot(0., midnight), snapshot(10., close), snapshot(0., close + 1),
            ])]), ..Default::default()
        };
        let bar = Candle::new(midnight, 100., 100., 100., 100., 1000.);
        // The raw portfolio test isolates the clock after execution preflight.
        let (_, stats) = run_single_symbol(
            "AAPL", 10000., &[bar], None, None, Some(&plan), None, None, &req, CandleInterval::Daily,
        ).unwrap();
        assert_eq!(stats.trades.len(), 1);
        assert_eq!(stats.trades[0].price, 100.);
    }

    /// BT #92: 비정상 candle.ts 는 `&candle_day[..4]` 슬라이싱 패닉이 아니라 오류다.
    #[test]
    fn bt92_invalid_candle_timestamp_returns_error_instead_of_panicking() {
        let request = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            market: "kr".into(), venue: Some("krx".into()),
            initial_capital: 1_000_000.0, ..Default::default()
        };
        let candles = [Candle::new(i64::MAX, 100., 100., 100., 100., 10.)];
        let error = run_single_symbol(
            "005930", request.initial_capital, &candles, None, None, None, None, None,
            &request, CandleInterval::Daily,
        ).unwrap_err();
        assert!(error.starts_with("CANDLE_TIMESTAMP_UNSUPPORTED"), "{error}");
    }
}
