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
///   atr_risk    N  →  floor(총자산 × N/100 ÷ (ATR × 배수))        (R3, 직전 확정 봉 Wilder ATR)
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
    stop_loss_atr_per_share: Option<f64>,
    atr_risk_atr: Option<f64>,
) -> i64 {
    if unit_cost <= 0.0 || affordable <= 0 {
        return 0;
    }
    let qty = match rule {
        // 총자산 × 위험% ÷ (ATR × 배수). ATR 이 없거나 0 이하면 0 — 고정 수량·전액으로 폴백하지 않는다.
        PositionSizingRule::AtrRisk { risk_pct, atr_multiplier, .. } => {
            portfolio_risk::atr_risk_qty(atr_risk_atr, equity, risk_pct, atr_multiplier) as f64
        }
        PositionSizingRule::EquityPct(pct) => (equity * pct / 100.0 / unit_cost).floor(),
        PositionSizingRule::CashPct(pct) => (cash * pct / 100.0 / unit_cost).floor(),
        PositionSizingRule::FixedCash(cash) => (cash / unit_cost).floor(),
        PositionSizingRule::FixedQty(qty) => qty.floor(),
        PositionSizingRule::RiskPct(pct) => {
            // 손절이 없으면 "얼마를 잃을지"가 정의되지 않는다. 임의로 전액을
            // 넣지 않고 진입을 포기한다 — 조용히 다른 규칙으로 바꿔 넣으면
            // 사용자가 지시한 리스크와 무관한 크기가 된다.
            // ATR 손절이면 1R = ATR × 배수(주당). ATR 이 아직 없으면(워밍업) 진입하지 않는다.
            let risk_per_share = if let Some(per_share) = stop_loss_atr_per_share {
                if !per_share.is_finite() || per_share <= 0.0 {
                    return 0;
                }
                per_share
            } else {
                let Some(stop_pct) = stop_loss_pct.filter(|value| value.is_finite() && *value > 0.0)
                else {
                    return 0;
                };
                let risk_per_share = unit_cost * stop_pct.clamp(0.01, 100.0) / 100.0;
                if !risk_per_share.is_finite() || risk_per_share <= 0.0 {
                    return 0;
                }
                risk_per_share
            };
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

use super::portfolio_risk::{self, BlockCounts, BuyGate, PortfolioRiskSummary, RiskLedger};
use super::{
    metrics::{
        candle_time_key_for_market, curve_epoch_key, legacy_naive_time_keys, percent_change, round2, round4, trade_time_string_for_market,
    },
    report::{OpenPositionSummary, TradeInfo},
    CandleInterval, RunRequest,
};

#[derive(Debug, Clone, Default)]
pub(crate) struct SymbolStats {
    pub fees: f64,
    pub turnover: f64,
    pub realized_profits: Vec<f64>,
    pub realized_profit_percents: Vec<f64>,
    pub trades: Vec<TradeInfo>,
    /// 호가 체결 모델에서 주문 신호가 났으나 그 봉의 호가 스냅샷이 없어 미체결된 횟수.
    pub missing_book_snapshot_signals: usize,
    /// 종료 시점 잔여 보유 포지션(없으면 `None`).
    pub open_position: Option<OpenPositionSummary>,
    /// R3 포트폴리오 위험 규칙이 이 종목의 매수를 막거나 줄인 건수.
    pub risk: BlockCounts,
    #[cfg(test)]
    pub trace: Vec<serde_json::Value>,
}

/// 공유 현금 포트폴리오(`equal_rebalance`)에서 한 종목이 보는 포트폴리오 문맥.
#[derive(Debug, Clone, Copy)]
pub(super) struct SharedContext {
    /// 이 종목을 뺀 나머지 종목의 평가액(수량 × 마지막 종가).
    pub others_value: f64,
    pub symbol_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepOutcome {
    /// 워밍업 구간 봉 — 아무 일도 하지 않았다.
    Skipped,
    /// 상장폐지 청산일 이후 — 이 종목은 더 진행하지 않는다.
    Done,
    Stepped,
}

/// 지연 체결 모델에서 대기 주문을 처리하는 순서. 공유 현금 원장은 매도(`Sells`) → 서킷브레이커 갱신 →
/// 매수(`Buys`) 로 나눠 부르고, 독립 슬리브는 한 번에(`Both`) 처리한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenSide {
    Both,
    Sells,
    Buys,
}

/// 현재 처리 중인 봉의 정보. 같은 봉의 일반 체결 뒤 리밸런싱이 이어질 때
/// 참여율 상한을 기체결 수량만큼 줄이기 위해(I5) 보관한다.
#[derive(Debug, Clone)]
struct BarState {
    candle: Candle,
    close: f64,
    candle_day: String,
    local_minutes: Option<u32>,
    filled_qty: i64,
    /// `intraday_hl` 장중 보호 청산 판정을 이 봉에서 이미 수행했는지(`OpenSide::Sells`→`Buys` 중복 방지).
    ran_intraday_exit: bool,
}

/// `next_bar_open`/`intraday_hl`: 신호 봉에서 정해 다음 봉 시가에 체결하는 대기 주문.
#[derive(Debug, Clone)]
struct OrderIntent {
    action: Action,
    reason: String,
    size: GraphOrderSize,
    adjustment: bool,
    post_fill: BTreeMap<String, serde_json::Value>,
    full_risk_exit: bool,
    /// 우선 청산·보호 청산·상장폐지 청산: 강세장 부분매도 규칙을 적용하지 않는다.
    skip_bull_sell: bool,
    bull: Option<bool>,
    /// O1: 지정가·스톱이 정한 체결가(시가 대신 쓴다). `None` = 기존 시가 체결.
    fill_price: Option<f64>,
    /// O1: 지정가는 호가 가격 그대로 체결한다(슬리피지 없음). 스톱은 트리거 뒤 시장가라 슬리피지를 적용한다.
    no_slippage: bool,
}

/// O1: 신호 봉에서 정한 지정가·스톱 대기 주문. 다음 봉부터 그 봉의 고저로 체결을 판정한다.
#[derive(Debug, Clone)]
struct PendingStrategyOrder {
    intent: OrderIntent,
    kind: crate::graph_runtime::model::StrategyOrderKind,
    target: f64,
    /// `time_in_force: DAY` — 같은 거래일 안의 다음 봉으로 이월한다. 아니면 다음 1봉만 유효.
    day: bool,
    signal_day: String,
}

/// O1: 주문 가격 오프셋을 적용하고 호가 단위에 맞춘 목표가·트리거가. 맞추는 방향은 항상
/// 체결이 더 어려운 쪽이다(지정가 매수·스톱 매도는 내림, 지정가 매도·스톱 매수는 올림).
fn strategy_order_target(
    rule: &crate::graph_runtime::model::StrategyOrderRule,
    signal_close: f64,
    is_buy: bool,
    tick_at: &dyn Fn(f64) -> Result<f64, String>,
) -> Result<Option<f64>, String> {
    use crate::graph_runtime::model::{OrderOffset, StrategyOrderKind};
    let raw = match rule.offset {
        OrderOffset::Pct(pct) => signal_close * (1.0 + pct / 100.0),
        OrderOffset::Ticks(ticks) => signal_close + ticks as f64 * tick_at(signal_close)?,
    };
    if !raw.is_finite() || raw <= 0.0 {
        return Ok(None);
    }
    let tick = tick_at(raw)?;
    let round_down = matches!((rule.kind, is_buy), (StrategyOrderKind::Limit, true) | (StrategyOrderKind::Stop, false));
    let steps = raw / tick;
    let snapped = if round_down { (steps + 1e-9).floor() } else { (steps - 1e-9).ceil() } * tick;
    Ok((snapped.is_finite() && snapped > 0.0).then_some(snapped))
}

/// 한 종목의 매매 상태. 단일 종목 실행(`run_single_symbol`, 독립 슬리브)과
/// 공유 현금 원장(`PortfolioLedger`)이 같은 체결 헬퍼를 쓰도록 분리했다.
pub(super) struct SymbolSim<'a> {
    symbol: &'a str,
    candles: &'a [Candle],
    buy: Option<&'a Condition>,
    sell: Option<&'a Condition>,
    graph_plan: Option<&'a RuntimeGraphPlan>,
    series_context: Option<&'a RuntimeSeriesContext>,
    session_definition: Option<&'a crate::session_evaluation::SessionDefinition>,
    req: &'a RunRequest,
    candle_interval: CandleInterval,
    feature_rows: &'a [super::HistoricalFeatureObservation],
    scale: i64,
    pub(super) position_qty: i64,
    pub(super) position_cost: i64,
    protect_state: ProtectState,
    protect_config: protection::ProtectConfig,
    regimes: Option<Vec<protection::RegimeValue>>,
    /// Wilder ATR per bar for an ATR trailing stop (`None` when not configured).
    protect_atr: Option<Vec<Option<f64>>>,
    daily_limit: Option<u64>,
    daily_date: String,
    daily_buys: u64,
    pub(super) stats: SymbolStats,
    /// BT #82-B: false = this symbol is outside the current dynamic universe, so
    /// no new buys (strategy or rebalance) are allowed. Always true otherwise.
    entry_allowed: bool,
    row: WatchBotStockRuntime,
    terminal_day: Option<String>,
    signal_start_ts: i64,
    done: bool,
    bar: Option<BarState>,
    /// 마지막으로 평가한 종가. 봉이 없는 시각의 평가에 이월한다.
    pub(super) last_close: f64,
    /// 체결로 인한 현금 증감(원장 단위, 매수 음수·매도 양수). 공유 현금 원장이 가져간다.
    cash_delta_units: i128,
    /// 매도 체결별 `(순매도대금 - 매각분 원가)` 합(원장 단위).
    pub(super) realized_net_pnl_units: i128,
    /// 현재 보유분의 최초 진입 봉 시각·인덱스(분할 추가 매수는 유지, 전량 청산 뒤 재진입 때 갱신).
    entry_ts: Option<i64>,
    entry_index: usize,
    /// 마지막으로 평가한 봉의 인덱스·시각.
    cur_index: usize,
    last_ts: i64,
    /// 다음 봉 시가에 체결할 대기 주문(`next_bar_open`·`intraday_hl`). 마지막 봉의 주문은 체결되지 않는다.
    pending: Option<OrderIntent>,
    /// O1: 전략 단위 지정가·스톱 대기 주문(최대 1건). 마지막 봉의 주문은 체결되지 않는다.
    strategy_order: Option<PendingStrategyOrder>,
    /// 공유 현금 원장의 2패스에서 매도 단계 뒤(Pass 2)로 미룬 현재 봉 종가 매수 신호.
    held_buy: Option<OrderIntent>,
    /// 현재 봉의 가용 시각(보호·사실 자료·세션 평가의 시계).
    settled_at: i64,
    /// R3: 매수 직전에 원장이 정해 주는 포트폴리오 상태. 위험 규칙이 꺼져 있으면 `None`.
    buy_gate: Option<BuyGate>,
}

/// 호가 매수 최대 체결 가능 수량. `book_fill` 총액이 현금을 넘으면 주문을 버리지
/// 않고, 호가 잔량과 가용 현금 안에서 살 수 있는 가장 큰 정수 수량을 찾는다.
/// 총비용(체결금액 + 수수료)은 수량에 단조 증가하므로 이분 탐색한다.
fn max_affordable_book_qty(
    levels: &[super::HistoricalBookLevel],
    requested: i64,
    cash: f64,
    scale: i64,
    commission_rate: f64,
) -> Option<(i64, f64)> {
    let priced = |qty: i64| -> Option<(i64, f64, f64)> {
        let (book_qty, vwap) = book_fill(levels, qty, true)?;
        let fill = ledger_price(vwap, scale) as f64 / scale as f64;
        let gross_units = ledger_price(fill, scale) * book_qty;
        let total = (gross_units + ledger_charge(gross_units, commission_rate)) as f64 / scale as f64;
        Some((book_qty, vwap, total))
    };
    let (depth_qty, _, _) = priced(requested)?;
    let (mut low, mut high) = (0_i64, depth_qty);
    while low < high {
        let mid = low + (high - low + 1) / 2;
        match priced(mid) {
            Some((_, _, total)) if total <= cash => low = mid,
            _ => high = mid - 1,
        }
    }
    if low < 1 {
        return None;
    }
    priced(low).map(|(qty, vwap, _)| (qty, vwap))
}

impl<'a> SymbolSim<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        symbol: &'a str,
        candles: &'a [Candle],
        buy: Option<&'a Condition>,
        sell: Option<&'a Condition>,
        graph_plan: Option<&'a RuntimeGraphPlan>,
        series_context: Option<&'a RuntimeSeriesContext>,
        session_definition: Option<&'a crate::session_evaluation::SessionDefinition>,
        req: &'a RunRequest,
        candle_interval: CandleInterval,
    ) -> Self {
        let feature_rows = req
            .feature_observations
            .get(symbol)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let protect_config = graph_plan.map(|p| p.risk.protection.clone()).unwrap_or_default();
        let regimes = protect_config.regime.as_ref().map(|config| {
            protection::bull_regime(config, &candles.iter().map(|c| c.close).collect::<Vec<_>>())
        });
        let protect_atr = protect_config
            .trail
            .as_ref()
            .and_then(|trail| trail.atr_period)
            .map(|period| crate::graph_runtime::state::atr_series(candles, period));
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
        Self {
            symbol,
            candles,
            buy,
            sell,
            graph_plan,
            series_context,
            session_definition,
            req,
            candle_interval,
            feature_rows,
            scale: ledger_scale(req.is_us()),
            position_qty: 0,
            position_cost: 0,
            protect_state: ProtectState::default(),
            protect_config,
            regimes,
            protect_atr,
            daily_limit: graph_plan.and_then(|p| p.risk.max_daily_buys_per_symbol),
            daily_date: String::new(),
            daily_buys: 0,
            stats: SymbolStats::default(),
            entry_allowed: true,
            row,
            terminal_day,
            signal_start_ts,
            done: false,
            bar: None,
            last_close: 0.0,
            cash_delta_units: 0,
            realized_net_pnl_units: 0,
            entry_ts: None,
            entry_index: 0,
            cur_index: 0,
            last_ts: 0,
            pending: None,
            strategy_order: None,
            held_buy: None,
            settled_at: 0,
            buy_gate: None,
        }
    }

    /// 백테스트 종료 시점에 남은 보유 포지션 요약. 회계(평가·청산)는 바꾸지 않고 그대로 읽는다.
    pub(super) fn open_position_summary(&self) -> Option<OpenPositionSummary> {
        if self.position_qty <= 0 || self.last_ts == 0 {
            return None;
        }
        let scale = self.scale as f64;
        let qty = self.position_qty as f64;
        let cost = self.position_cost as f64 / scale;
        let market_value = qty * self.last_close;
        let unrealized = market_value - cost;
        let (entry_time, holding_bars, holding_days) = self.holding_at(self.last_ts, self.cur_index);
        Some(OpenPositionSummary {
            symbol: self.symbol.to_string(),
            quantity: self.position_qty,
            avg_entry_price: round4(cost / qty),
            mark_price: round4(self.last_close),
            market_value: round2(market_value),
            unrealized_pnl: round2(unrealized),
            unrealized_pnl_pct: round2(percent_change(cost, market_value)),
            entry_time,
            holding_bars: holding_bars.unwrap_or(0),
            holding_days: holding_days.unwrap_or(0.0),
        })
    }

    /// 진입 시각 문자열·보유 봉 수·보유 일수. 진입 기록이 없으면 모두 `None`.
    fn holding_at(&self, exit_ts: i64, exit_index: usize) -> (Option<String>, Option<u64>, Option<f64>) {
        let Some(entry_ts) = self.entry_ts else { return (None, None, None) };
        (
            Some(trade_time_string_for_market(entry_ts, self.candle_interval, self.req.is_us())),
            Some(exit_index.saturating_sub(self.entry_index) as u64),
            Some(round2((exit_ts - entry_ts).max(0) as f64 / 86_400.0)),
        )
    }

    /// 미장 분봉의 주문창(`premarket`/`regular`/`after`/`daytime`) 게이트. 지표 입력은 모든
    /// 세션 봉을 쓰지만 진입 주문은 선택한 창의 봉(시작 시각 기준)에서만 낸다 — LEAN
    /// 코드젠의 `order_window` 게이트와 같다. 국장·일봉 이상·창 미지정은 항상 열려 있다.
    fn order_window_open(&self, ts: i64) -> bool {
        if !self.req.is_us() || !self.candle_interval.is_intraday() {
            return true;
        }
        match self.req.order_window() {
            Some(window) => crate::us_session::at(ts).code == window,
            None => true,
        }
    }

    pub(super) fn take_cash_delta_units(&mut self) -> i128 {
        std::mem::take(&mut self.cash_delta_units)
    }

    pub(super) fn is_done(&self) -> bool {
        self.done
    }

    /// 주어진 시각의 봉 위치. 없으면 `None`.
    pub(super) fn index_at(&self, ts: i64) -> Option<usize> {
        self.candles.binary_search_by_key(&ts, |c| c.ts).ok()
    }

    fn candle_day_of(&self, ts: i64) -> Result<String, String> {
        chrono::DateTime::from_timestamp(ts, 0)
            .map(|utc| {
                if self.candle_interval.is_intraday() && self.req.is_us() {
                    crate::us_session::local_naive_from_epoch(ts).format("%Y%m%d").to_string()
                } else if self.candle_interval.is_intraday() {
                    utc.with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string()
                } else {
                    utc.format("%Y%m%d").to_string()
                }
            })
            .ok_or_else(|| format!("CANDLE_TIMESTAMP_UNSUPPORTED: {} {ts}", self.symbol))
    }

    fn fill_tick(&self, candle_day: &str, price: f64) -> Result<f64, String> {
        if self.req.is_us() {
            return Ok(0.0);
        }
        let date = format!("{}-{}-{}", &candle_day[..4], &candle_day[4..6], &candle_day[6..]);
        let instrument = self.req.krx_instruments.get(self.symbol)
            .ok_or_else(|| format!("KRX_TICK_METADATA_UNAVAILABLE: {}", self.symbol))?;
        super::krx_tick::tick_size(price, &date, instrument).map_err(|error| error.to_string())
    }

    fn book_at(&self, ts: i64) -> Option<&'a super::HistoricalBookSnapshot> {
        let rows = self.req.book_snapshots.get(self.symbol)?;
        let key = candle_time_key_for_market(ts, self.candle_interval, self.req.is_us());
        rows.get(&key).or_else(|| {
            legacy_naive_time_keys(ts, self.candle_interval, self.req.is_us())
                .iter()
                .find_map(|legacy| rows.get(legacy))
        })
    }

    /// 같은 봉에서 이미 체결된 수량을 뺀 참여율 잔여 한도(I5). 상한이 없으면 `None`.
    fn remaining_participation(&self, bar: &BarState) -> Option<i64> {
        participation_cap(bar.candle.volume, self.req.max_volume_participation_pct)
            .map(|cap| (cap - bar.filled_qty).max(0))
    }

    /// 체결 후 호가 보정(`order_book`)과 참여율을 적용한 매수 수량·체결가를 정한다.
    /// 일반 신호와 리밸런싱이 같이 쓴다. 체결 불가면 `None`.
    fn finalize_buy(
        &mut self,
        bar: &BarState,
        mut qty: i64,
        cash: f64,
        candle_close_fill: f64,
    ) -> Result<Option<(i64, f64)>, String> {
        if let Some(cap) = self.remaining_participation(bar) {
            qty = qty.min(cap);
        }
        if qty <= 0 {
            return Ok(None);
        }
        if self.req.fill_model != "order_book" {
            return Ok(Some((qty, candle_close_fill)));
        }
        let commission = self.req.commission_rate_for(self.symbol)?;
        let Some(snapshot) = self.book_at(bar.candle.ts) else {
            self.stats.missing_book_snapshot_signals += 1;
            return Ok(None);
        };
        // The book is executable liquidity: use its depth-weighted price and do
        // not layer candle slippage on top. Cash shortage shrinks the order to the
        // largest affordable quantity instead of dropping it to zero.
        Ok(max_affordable_book_qty(&snapshot.asks, qty, cash, self.scale, commission)
)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_buy(
        &mut self,
        bar: &mut BarState,
        qty: i64,
        fill_price: f64,
        reason: &str,
        post_fill: &BTreeMap<String, serde_json::Value>,
        cash: &mut f64,
        count_daily: bool,
    ) -> Result<(), String> {
        let scale = self.scale;
        let fill = ledger_price(fill_price, scale) as f64 / scale as f64;
        // 슬리피지는 체결가에 이미 반영됐다 — 여기서 또 빼면 이중 계상이다.
        let gross_units = ledger_price(fill, scale) * qty;
        let gross = gross_units as f64 / scale as f64;
        // 수수료는 **원 미만 절사** — KRX 실무와 같다. 소수를 남기면 f64(Rust)와
        // decimal(LEAN)의 반올림 잔차가 거래마다 쌓여 `floor(현금 ÷ 주당비용)`
        // 경계에서 1주가 갈렸다(619거래 중 4건 실측). 절사하면 현금이 정수로 유지된다.
        let fee_units = ledger_charge(gross_units, self.req.commission_rate_for(self.symbol)?);
        let fee = fee_units as f64 / scale as f64;
        let total = (gross_units + fee_units) as f64 / scale as f64;
        *cash -= total;
        self.cash_delta_units -= i128::from(gross_units + fee_units);
        let previous_qty = self.row.strategy_qty.unwrap_or_default();
        if self.position_qty == 0 {
            self.entry_ts = Some(bar.candle.ts);
            self.entry_index = self.cur_index;
        }
        self.position_qty += qty;
        self.position_cost += gross_units + fee_units;
        if count_daily {
            self.daily_buys += 1;
        }
        if self.protect_config.enabled() {
            protection::on_fill(&mut self.protect_state, FillSide::Buy, self.position_qty, fill, previous_qty == 0);
        }
        self.row.strategy_qty = Some(self.position_qty as u64);
        self.row.strategy_cost_amount = Some(self.position_cost as u64);
        self.row.strategy_avg_entry_price =
            Some(self.position_cost as f64 / (self.position_qty as f64 * scale as f64));
        self.row.strategy_peak_price =
            Some(self.row.strategy_peak_price.map(|value| value.max(bar.close)).unwrap_or(bar.close));
        self.row.strategy_trough_price =
            Some(self.row.strategy_trough_price.map(|value| value.min(bar.close)).unwrap_or(bar.close));
        sync_builtin_state_from_fill(
            &mut self.row,
            crate::strategy_runtime_types::Side::Buy,
            previous_qty,
            bar.close,
        );
        apply_graph_state_updates(&mut self.row, post_fill);
        self.stats.fees += fee;
        self.stats.turnover += gross;
        self.stats.trades.push(TradeInfo {
            reason: reason.to_string(),
            symbol: self.symbol.to_string(),
            direction: "Buy".to_string(),
            fee: round2(fee),
            quantity: qty,
            // 원종가가 아니라 **실제 체결가**를 남긴다 — 종가를 적으면 거래 내역만
            // 보고는 슬리피지가 반영됐는지 알 수 없다.
            price: round4(fill),
            time: trade_time_string_for_market(bar.candle.ts, self.candle_interval, self.req.is_us()),
            profit: None,
            profit_percent: None,
            entry_time: None,
            holding_bars: None,
            holding_days: None,
        });
        bar.filled_qty += qty;
        Ok(())
    }

    /// 매도 체결가 기준(`reference`)과 호가·참여율을 적용한 수량·체결가. 체결 불가면 `None`.
    fn finalize_sell(
        &mut self,
        bar: &BarState,
        qty: i64,
        reference: f64,
    ) -> Result<Option<(i64, f64)>, String> {
        let slippage = self.req.slippage;
        self.finalize_sell_with(bar, qty, reference, slippage)
    }

    fn finalize_sell_with(
        &mut self,
        bar: &BarState,
        mut qty: i64,
        reference: f64,
        slippage: f64,
    ) -> Result<Option<(i64, f64)>, String> {
        if let Some(cap) = self.remaining_participation(bar) {
            qty = qty.min(cap);
        }
        if qty <= 0 {
            return Ok(None);
        }
        let price = if self.req.fill_model == "order_book" {
            let Some(snapshot) = self.book_at(bar.candle.ts) else {
                self.stats.missing_book_snapshot_signals += 1;
                return Ok(None);
            };
            match book_fill(&snapshot.bids, qty, false) {
                Some((book_qty, price)) => {
                    qty = qty.min(book_qty);
                    price
                }
                None => return Ok(None),
            }
        } else {
            let tick = self.fill_tick(&bar.candle_day, reference)?;
            market_fill_price(reference, slippage, false, self.req.is_us(), tick)
        };
        Ok((qty > 0).then_some((qty, price)))
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_sell(
        &mut self,
        bar: &mut BarState,
        qty: i64,
        fill_price: f64,
        reason: &str,
        post_fill: &mut BTreeMap<String, serde_json::Value>,
        cash: &mut f64,
    ) -> Result<(), String> {
        let scale = self.scale;
        let candle_day = bar.candle_day.clone();
        let fill = ledger_price(fill_price, scale) as f64 / scale as f64;
        let gross_units = ledger_price(fill, scale) * qty;
        let gross = gross_units as f64 / scale as f64;
        // 수수료·거래세 **각각** 원 미만 절사(KRX 실무). 매도세는 종목의 체결일
        // 기간표(ETF·ETN 0), 미장은 거래세 대신 SEC·TAF(센트 올림).
        let fee_units = ledger_charge(gross_units, self.req.commission_rate_for(self.symbol)?);
        let trading_date = format!("{}-{}-{}", &candle_day[..4], &candle_day[4..6], &candle_day[6..]);
        let tax_units = self.req.sell_charge_units(self.symbol, &trading_date, gross_units, qty, scale)?;
        let fee = fee_units as f64 / scale as f64;
        let tax = tax_units as f64 / scale as f64;
        let net_units = gross_units - fee_units - tax_units;
        let net = net_units as f64 / scale as f64;
        *cash += net;
        self.cash_delta_units += i128::from(net_units);
        // Cost basis of the portion being sold, proportional to holding.
        let cost_units_sold = sold_cost(self.position_cost, qty, self.position_qty);
        self.realized_net_pnl_units += i128::from(net_units - cost_units_sold);
        let cost_basis_sold = cost_units_sold as f64 / scale as f64;
        let profit = (net_units - cost_units_sold) as f64 / scale as f64;
        let profit_percent = percent_change(cost_basis_sold, net);
        let previous_qty = self.row.strategy_qty.unwrap_or_default();
        self.stats.fees += fee + tax;
        self.stats.turnover += gross;
        self.stats.realized_profits.push(profit);
        self.stats.realized_profit_percents.push(profit_percent);
        let (entry_time, holding_bars, holding_days) = self.holding_at(bar.candle.ts, self.cur_index);
        self.stats.trades.push(TradeInfo {
            reason: reason.to_string(),
            symbol: self.symbol.to_string(),
            direction: "Sell".to_string(),
            fee: round2(fee + tax),
            quantity: qty,
            price: round4(fill),
            time: trade_time_string_for_market(bar.candle.ts, self.candle_interval, self.req.is_us()),
            profit: Some(round2(profit)),
            profit_percent: Some(round2(profit_percent)),
            entry_time,
            holding_bars,
            holding_days,
        });
        if qty < self.position_qty {
            crate::graph_runtime::state::strip_full_exit_updates(post_fill);
        }
        let exit_is_loss = crate::graph_runtime::state::full_exit_is_loss(&self.row, fill);
        self.position_qty -= qty;
        self.position_cost -= cost_units_sold;
        if self.protect_config.enabled() {
            protection::on_fill(&mut self.protect_state, FillSide::Sell, self.position_qty, fill, false);
        }
        protection::settle_latch(&mut self.protect_state, self.position_qty, 0);
        if self.position_qty == 0 {
            self.entry_ts = None;
            self.position_cost = 0;
            self.row.strategy_qty = Some(0);
            self.row.strategy_cost_amount = Some(0);
            self.row.strategy_avg_entry_price = None;
            self.row.strategy_peak_price = None;
            self.row.strategy_trough_price = None;
        } else {
            self.row.strategy_qty = Some(self.position_qty as u64);
            self.row.strategy_cost_amount = Some(self.position_cost as u64);
            self.row.strategy_avg_entry_price =
                Some(self.position_cost as f64 / (self.position_qty as f64 * scale as f64));
        }
        sync_builtin_state_from_fill(
            &mut self.row,
            crate::strategy_runtime_types::Side::Sell,
            previous_qty,
            bar.close,
        );
        apply_graph_state_updates(&mut self.row, post_fill);
        if self.position_qty == 0 {
            crate::graph_runtime::state::record_exit_timestamp(&mut self.row, bar.candle.ts, exit_is_loss);
        }
        bar.filled_qty += qty;
        Ok(())
    }

    /// 신호를 체결한다. `px` 는 체결 기준가(`candle_close` 는 종가, 지연 체결은 시가)이고
    /// `sell_ref` 는 매도 체결 기준가다.
    #[allow(clippy::too_many_arguments)]
    fn place_order(
        &mut self,
        bar: &mut BarState,
        intent: &mut OrderIntent,
        px: f64,
        sell_ref: f64,
        book: Option<&'a super::HistoricalBookSnapshot>,
        history: &[Candle],
        cash: &mut f64,
        others_value: f64,
        shared: Option<SharedContext>,
    ) -> Result<(), String> {
        let req = self.req;
        let scale = self.scale;
        let symbol = self.symbol;
        let graph_plan = self.graph_plan;
        let candle_day = bar.candle_day.clone();
        let strategy_sizing = graph_plan.and_then(|plan| plan.position_sizing);
        let strategy_stop_loss_pct = graph_plan.and_then(|plan| plan.risk.stop_loss_pct);
        let strategy_stop_loss_atr = graph_plan.and_then(|plan| plan.risk.stop_loss_atr);
        let graph_size = intent.size;
        match intent.action {
            // A `Full` buy only opens a flat position (legacy semantics). A
            // fractional/absolute buy is a `scale_in` and may add to an open one.
            Action::Buy if px > 0.0 && (self.position_qty == 0 || intent.adjustment)
                && !(req.fill_model == "order_book" && book.is_none()) => {
                // 체결가는 호가 단위에 맞아떨어져야 한다. 수량 계산도 원종가가 아니라
                // 실제 체결가 기준이어야 자금이 맞는다.
                let order_book = req.fill_model == "order_book";
                let reference_price = if order_book {
                    book.and_then(|snapshot| {
                        book_fill(&snapshot.asks, 1, true).map(|(_, price)| price)
                    })
                    .unwrap_or(0.0)
                } else {
                    market_fill_price(px, if intent.no_slippage { 0.0 } else { req.slippage }, true, req.is_us(), self.fill_tick(&candle_day, px)?)
                };
                let fill = ledger_price(reference_price, scale) as f64 / scale as f64;
                let unit_cost = fill * (1.0 + req.commission_rate_for(symbol)?);
                // R3: 공유 현금 원장이 건 포트폴리오 위험 게이트. 서킷브레이커 발동 중에는 신규 진입·추가 매수를
                // 모두 막고(D539 — 매도는 이 분기에 오지 않는다), 보유 종목 수 한도는 미보유 종목의 신규 진입에만 건다.
                let policy = graph_plan.map(|plan| &plan.risk.policy);
                let gate = self.buy_gate;
                if let Some(gate) = gate {
                    if gate.entries_blocked {
                        self.stats.risk.circuit_breaker += 1;
                        return Ok(());
                    }
                    if self.position_qty == 0
                        && policy.and_then(|p| p.max_open_positions).is_some_and(|limit| gate.open_positions >= limit)
                    {
                        self.stats.risk.max_open_positions += 1;
                        return Ok(());
                    }
                }
                let affordable = if unit_cost > 0.0 {
                    (*cash / unit_cost).floor() as i64
                } else {
                    0
                };
                let base = episode_base_qty(&self.row, affordable);
                let equity = *cash + self.position_qty as f64 * px + others_value;
                let vol_target = policy.and_then(|p| p.volatility_target);
                // 변동성 목표는 기본 사이징 수량에 곱하는 사후 스케일러다. 현금 한도(`affordable`)로 먼저 깎은
                // 수량에 곱하면 목표보다 더 줄어들므로, 기본 수량은 한도 없이 구하고 아래에서 현금 상한을 건다.
                let sizing_cap = if vol_target.is_some() && affordable > 0 { i64::MAX } else { affordable };
                // 단계별 사이징(scale_in/scale_out)이 있으면 그쪽이 더 구체적이라
                // 우선한다. 없을 때만 전략 기본값을 쓴다.
                let mut qty = if graph_size == GraphOrderSize::Full {
                    match strategy_sizing {
                        Some(rule) => {
                            let atr_risk_atr = match rule {
                                PositionSizingRule::AtrRisk { atr_period, .. } => {
                                    crate::graph_runtime::state::latest_atr(history, atr_period)
                                }
                                _ => None,
                            };
                            let sized = resolve_strategy_sizing(
                                rule,
                                equity,
                                *cash,
                                unit_cost,
                                sizing_cap,
                                strategy_stop_loss_pct,
                                strategy_stop_loss_atr.and_then(|rule| {
                                    crate::graph_runtime::state::latest_atr(history, rule.period)
                                        .map(|atr| atr * rule.multiplier)
                                }).or_else(|| strategy_stop_loss_atr.map(|_| 0.0)),
                                atr_risk_atr,
                            );
                            if sized == 0 && matches!(rule, PositionSizingRule::AtrRisk { .. }) {
                                self.stats.risk.sizing_fail_closed += 1;
                            }
                            sized
                        }
                        None => {
                            let mut shares = resolve_buy_shares(graph_size, sizing_cap, base, self.position_qty);
                            // 공유 현금에서 첫 종목이 현금 전부를 독식하지 않도록 종목당
                            // 목표 평가액(총자산 ÷ 슬롯 수)까지만 신규 진입한다. 슬롯 수는 원장이 정한다
                            // (공유 현금은 `max_open_positions` 와 종목 수 중 작은 쪽, 리밸런싱은 종목 수).
                            if let Some(ctx) = shared.filter(|_| unit_cost > 0.0) {
                                let sleeve = equity / ctx.symbol_count.max(1) as f64;
                                let room = (sleeve - self.position_qty as f64 * px).max(0.0);
                                shares = shares.min((room / unit_cost).floor() as i64);
                            }
                            shares
                        }
                    }
                } else {
                    resolve_buy_shares(graph_size, sizing_cap, base, self.position_qty)
                };
                if let (Some(target), true) = (vol_target, qty > 0) {
                    // 직전 확정 종가로 잰 실현 변동성이 목표보다 높으면 줄인다. 자료 부족·0 분산·연환산 불가는
                    // 원래 수량으로 되돌리지 않고 진입을 막는다.
                    let closes: Vec<f64> = history[history.len().saturating_sub(target.lookback_bars + 1)..]
                        .iter()
                        .map(|c| c.close)
                        .collect();
                    let bars_per_year = portfolio_risk::bars_per_year(self.candle_interval, req.stream_minutes_per_day());
                    qty = match portfolio_risk::volatility_scale(&closes, &target, bars_per_year) {
                        Some(scale) => (qty as f64 * scale).floor() as i64,
                        None => 0,
                    };
                    if qty <= 0 {
                        self.stats.risk.sizing_fail_closed += 1;
                    }
                }
                qty = qty.min(affordable);
                if let Some(cap) = policy.and_then(|p| p.max_position_size) {
                    let remaining = (equity * cap - self.position_qty as f64 * px).max(0.0);
                    qty = qty.min((remaining / unit_cost).floor().max(0.0) as i64);
                }
                // 최소 현금 유보: 총자산 기준 유보선을 넘겨 쓰지 못하게 수수료 포함 단가로 상한을 건다.
                let mut cash_limit = *cash;
                if let Some(gate) = gate.filter(|gate| gate.reserve_cash > 0.0) {
                    cash_limit = (*cash - gate.reserve_cash).max(0.0);
                    let spendable_qty = if unit_cost > 0.0 { (cash_limit / unit_cost).floor() as i64 } else { 0 };
                    if qty > spendable_qty {
                        qty = spendable_qty;
                        self.stats.risk.min_cash_reserve += 1;
                    }
                }
                if qty > 0 {
                    if let Some((qty, price)) = self.finalize_buy(bar, qty, cash_limit, reference_price)? {
                        let reason = intent.reason.clone();
                        self.apply_buy(bar, qty, price, &reason, &intent.post_fill, cash, true)?;
                    }
                }
            }
            // 호가 체결인데 그 봉의 호가 스냅샷이 없으면 미체결로 두고 건수를 센다.
            Action::Buy if px > 0.0 && (self.position_qty == 0 || intent.adjustment) => {
                self.stats.missing_book_snapshot_signals += 1;
            }
            Action::Sell if self.position_qty > 0 && px > 0.0 => {
                let base = episode_base_qty(&self.row, self.position_qty);
                let mut qty = resolve_sell_shares(graph_size, self.position_qty, base);
                if !intent.skip_bull_sell {
                    qty = protection::bull_sell_qty(&self.protect_config, intent.bull, self.position_qty, qty);
                }
                let sell_slippage = if intent.no_slippage { 0.0 } else { req.slippage };
                if let Some((qty, price)) = self.finalize_sell_with(bar, qty, sell_ref, sell_slippage)? {
                    let reason = intent.reason.clone();
                    self.apply_sell(bar, qty, price, &reason, &mut intent.post_fill, cash)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 체결 시점의 매수 허용 조건: 주문 가능 창·진입 허용·보호 래치·상장폐지 당일·일일 한도·진입창.
    fn buy_allowed_on(&self, bar: &BarState) -> bool {
        self.entry_allowed
            && self.order_window_open(bar.candle.ts)
            && !self.protect_state.latched
            && self.terminal_day.as_deref() != Some(bar.candle_day.as_str())
            && !self.daily_limit.is_some_and(|limit| self.daily_buys >= limit)
            && self.graph_plan.is_none_or(|plan| {
                let policy = &plan.risk.policy;
                !(policy.entry_after.is_some() || policy.entry_before.is_some())
                    || bar.local_minutes.is_some_and(|minutes| policy.entry_open(minutes))
            })
    }

    /// 호가 단위. 국장은 가격대별 KRX 단위, 미장은 1달러 이상 0.01·미만 0.0001.
    fn order_tick(&self, candle_day: &str, price: f64) -> Result<f64, String> {
        if self.req.is_us() {
            return Ok(if price >= 1.0 { 0.01 } else { 0.0001 });
        }
        self.fill_tick(candle_day, price)
    }

    /// O1: 이 봉의 고저로 대기 중인 전략 지정가·스톱의 체결을 판정한다. 신규 신호 평가 전에 호출한다.
    /// 만료(BAR 은 1봉, DAY 는 거래일이 바뀌면)·조건 불충족(보유 상태 변화)은 주문을 폐기하고,
    /// DAY 주문은 미체결·매수 불허 동안 같은 거래일 안에서 이월한다.
    #[allow(clippy::too_many_arguments)]
    fn try_fill_strategy_order(
        &mut self,
        bar: &mut BarState,
        order: PendingStrategyOrder,
        history_before: &[Candle],
        cash: &mut f64,
        others_value: f64,
        shared: Option<SharedContext>,
    ) -> Result<(), String> {
        use crate::graph_runtime::model::StrategyOrderKind;
        if order.day && bar.candle_day != order.signal_day {
            return Ok(());
        }
        let buy = matches!(order.intent.action, Action::Buy);
        let still_valid = if buy {
            if order.intent.adjustment { self.position_qty > 0 } else { self.position_qty == 0 }
        } else {
            self.position_qty > 0
        };
        if !still_valid {
            return Ok(());
        }
        let candle = bar.candle;
        let target = order.target;
        let touched = candle.open.is_finite()
            && candle.open > 0.0
            && candle.high.is_finite()
            && candle.high > 0.0
            && candle.low.is_finite()
            && candle.low > 0.0
            && match (order.kind, buy) {
                (StrategyOrderKind::Limit, true) => candle.low <= target,
                (StrategyOrderKind::Limit, false) => candle.high >= target,
                (StrategyOrderKind::Stop, true) => candle.high >= target,
                (StrategyOrderKind::Stop, false) => candle.low <= target,
            };
        if !touched || (buy && !self.buy_allowed_on(bar)) {
            if order.day {
                self.strategy_order = Some(order);
            }
            return Ok(());
        }
        // 갭: 지정가는 시가가 유리하면 시가(가격 개선), 스톱은 시가가 이미 넘었으면 시가에 체결한다.
        let price = match (order.kind, buy) {
            (StrategyOrderKind::Limit, true) | (StrategyOrderKind::Stop, false) => candle.open.min(target),
            (StrategyOrderKind::Limit, false) | (StrategyOrderKind::Stop, true) => candle.open.max(target),
        };
        let mut intent = order.intent;
        intent.fill_price = Some(price);
        intent.no_slippage = order.kind == StrategyOrderKind::Limit;
        self.fill_pending(bar, intent, history_before, cash, others_value, shared)
    }

    /// 이전 봉에서 대기 중이던 주문을 이 봉 시가에 체결한다. 체결 시점의 조건
    /// (주문 가능 창·진입 허용·일일 매수 한도·보호 래치·상장폐지)을 다시 확인한다.
    #[allow(clippy::too_many_arguments)]
    fn fill_pending(
        &mut self,
        bar: &mut BarState,
        mut order: OrderIntent,
        history_before: &[Candle],
        cash: &mut f64,
        others_value: f64,
        shared: Option<SharedContext>,
    ) -> Result<(), String> {
        let open = order.fill_price.unwrap_or(bar.candle.open);
        if !open.is_finite() || open <= 0.0 {
            return Ok(());
        }
        let ts = bar.candle.ts;
        match order.action {
            Action::Buy => {
                if !self.buy_allowed_on(bar) {
                    return Ok(());
                }
                // 진입 시각은 신호 봉이 아니라 실제 체결 봉이다(time_stop 기준).
                if order.post_fill.get("entry_time").is_some_and(|v| !v.is_null()) {
                    order.post_fill.insert("entry_time".into(), serde_json::Value::from(ts));
                }
            }
            Action::Sell => {}
            Action::Hold => return Ok(()),
        }
        let fresh_entry = self.position_qty == 0;
        let mut fill_bar = BarState { close: open, ..bar.clone() };
        self.place_order(&mut fill_bar, &mut order, open, open, None, history_before, cash, others_value, shared)?;
        bar.filled_qty = fill_bar.filled_qty;
        if fresh_entry && self.position_qty > 0 {
            // 시가 진입이므로 보유 중 고저 추적은 진입가에서 시작한다(체결 전 고가를 쓰지 않는다).
            self.row.strategy_peak_price = Some(open);
            self.row.strategy_trough_price = Some(open);
        }
        Ok(())
    }

    /// `intraday_hl`: 이 봉의 시가·고가·저가로 보호 청산·익절 터치를 판정해 체결한다.
    /// 규칙 ② 손절 계열 우선, 규칙 ③ 시가가 이미 선을 넘었으면 시가, 아니면 선 가격에 체결한다.
    /// 호출 시점의 고점(`strategy_peak_price`)은 이 봉의 고가를 반영하기 전 값이다.
    fn intraday_exit(&mut self, bar: &mut BarState, history_before: &[Candle], cash: &mut f64) -> Result<(), String> {
        if self.position_qty <= 0 {
            return Ok(());
        }
        let Some(plan) = self.graph_plan else { return Ok(()) };
        let candle = bar.candle;
        let (open, high, low) = (candle.open, candle.high, candle.low);
        if !(open.is_finite() && high.is_finite() && low.is_finite() && open > 0.0) {
            return Ok(());
        }
        let Some(entry) = self.row.strategy_avg_entry_price.filter(|v| v.is_finite() && *v > 0.0) else {
            return Ok(());
        };
        let risk = &plan.risk;
        let peak = self.row.strategy_peak_price.unwrap_or(entry).max(entry);
        let state_f64 = |key: &str| {
            self.row.graph_state.get(key).and_then(|v| v.as_f64()).filter(|v| v.is_finite() && *v > 0.0)
        };
        let entry_atr = state_f64(crate::graph_runtime::state::STATE_ENTRY_ATR);
        let entry_tp_atr = state_f64(crate::graph_runtime::state::STATE_ENTRY_TP_ATR);
        let qty = self.position_qty as f64;

        // (선, 사유) — 손절 계열.
        let mut stops: Vec<(f64, &'static str)> = Vec::new();
        if risk.policy.auto_sell {
            if let Some(rule) = risk.stop_loss_atr {
                if let Some(atr) = entry_atr {
                    stops.push((entry - atr * rule.multiplier, "STOP_LOSS"));
                }
            } else if let Some(pct) = risk.stop_loss_pct.filter(|v| v.is_finite() && *v >= 0.0) {
                match risk.stop_loss_basis {
                    crate::graph_runtime::model::StopLossBasis::EntryPct => {
                        stops.push((entry * (1.0 - pct / 100.0), "STOP_LOSS"));
                    }
                    crate::graph_runtime::model::StopLossBasis::EquityPct => {
                        if let Some(equity) = state_f64("account_equity") {
                            stops.push((entry - equity * pct / 100.0 / qty, "STOP_LOSS"));
                        }
                    }
                }
            }
            if risk.protection.trail.is_none() {
                if let Some(rule) = risk.trailing_stop_atr {
                    if let Some(atr) = crate::graph_runtime::state::latest_atr(history_before, rule.period) {
                        stops.push((peak - atr * rule.multiplier, "TRAILING_STOP"));
                    }
                } else if let Some(pct) = risk.trailing_stop_pct.filter(|v| v.is_finite() && *v >= 0.0) {
                    stops.push((peak * (1.0 - pct / 100.0), "TRAILING_STOP"));
                }
            }
            if let Some(pct) = risk.break_even_pct.filter(|v| v.is_finite() && *v >= 0.0) {
                if peak >= entry * (1.0 + pct / 100.0) {
                    stops.push((entry, "BREAK_EVEN"));
                }
            }
        }
        if let (Some(level), Some(source)) = (self.protect_state.exit_level, self.protect_state.exit_level_source) {
            stops.push((level, match source {
                protection::LevelSource::Trail => "PROTECT_TRAIL",
                protection::LevelSource::Protect => "PROTECT_PROFIT",
            }));
        }
        let stop_hit = stops
            .iter()
            .filter(|(level, _)| level.is_finite() && *level > 0.0 && low <= *level)
            .max_by(|a, b| {
                ((open <= a.0), a.0).partial_cmp(&((open <= b.0), b.0)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied();

        let mut target: Option<f64> = None;
        if risk.policy.auto_sell {
            if let Some(rule) = risk.take_profit_atr {
                if let Some(atr) = entry_tp_atr {
                    target = Some(entry + atr * rule.multiplier);
                }
            } else if let Some(multiple) = risk.take_profit_r_multiple {
                let one_r = if let Some(rule) = risk.stop_loss_atr {
                    entry_atr.map(|a| a * rule.multiplier)
                } else {
                    risk.stop_loss_pct.filter(|v| v.is_finite() && *v > 0.0).and_then(|pct| match risk.stop_loss_basis {
                        crate::graph_runtime::model::StopLossBasis::EntryPct => Some(entry * pct / 100.0),
                        crate::graph_runtime::model::StopLossBasis::EquityPct => {
                            state_f64("account_equity").map(|equity| equity * pct / 100.0 / qty)
                        }
                    })
                };
                if let Some(one_r) = one_r.filter(|v| v.is_finite() && *v > 0.0) {
                    target = Some(entry + multiple * one_r);
                }
            } else if let Some(pct) = risk.take_profit_pct.filter(|v| v.is_finite() && *v >= 0.0) {
                target = Some(entry * (1.0 + pct / 100.0));
            }
        }
        let take_hit = target.filter(|level| level.is_finite() && *level > 0.0 && high >= *level);

        let (reference, reason) = if let Some((level, reason)) = stop_hit {
            (if open <= level { open } else { level }, reason)
        } else if let Some(level) = take_hit {
            (if open >= level { open } else { level }, "TAKE_PROFIT")
        } else {
            return Ok(());
        };
        if let Some((qty, price)) = self.finalize_sell(bar, self.position_qty, reference)? {
            let mut none = BTreeMap::new();
            self.apply_sell(bar, qty, price, reason, &mut none, cash)?;
        }
        Ok(())
    }

    fn is_deferred(&self) -> bool {
        matches!(self.req.fill_model.as_str(), "next_bar_open" | "intraday_hl")
    }

    fn has_open_phase(&self) -> bool {
        self.is_deferred() || self.strategy_order.is_some()
    }

    pub(super) fn set_buy_gate(&mut self, gate: Option<BuyGate>) {
        self.buy_gate = gate;
    }

    pub(super) fn mark_close(&mut self) {
        if let Some(candle) = self.candles.get(self.cur_index) {
            self.last_close = candle.close.max(0.0);
        }
    }

    /// 봉 하나를 맞이할 준비: 취소·상장폐지·워밍업을 걸러내고 현재 봉 상태를 만든다.
    /// 거래는 아직 하지 않는다(공유 현금 원장이 종목마다 단계별로 호출한다).
    pub(super) fn prepare_bar(&mut self, index: usize) -> Result<StepOutcome, String> {
        let candles = self.candles;
        let req = self.req;
        if req.cancel_token.as_ref().is_some_and(|t| t.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(super::BACKTEST_CANCELLED.to_string());
        }
        let candle = candles[index];
        let close = candle.close.max(0.0);
        let candle_day = self.candle_day_of(candle.ts)?;
        self.bar = None;
        self.held_buy = None;
        if self
            .terminal_day
            .as_deref()
            .is_some_and(|terminal| candle_day.as_str() > terminal)
        {
            self.done = true;
            return Ok(StepOutcome::Done);
        }

        // 워밍업 구간: 지표는 캔들 배열 전체로 계산되므로 여기서 할 일이 없다.
        // 시그널 평가와 주문, equity 곡선 기록만 건너뛴다.
        if candle.ts < self.signal_start_ts {
            return Ok(StepOutcome::Skipped);
        }
        self.cur_index = index;
        self.last_ts = candle.ts;
        // ROAD-DATA-3/LOOP-4: the availability timestamp is the only admission
        // clock. Later revisions and future news/fundamentals remain invisible.
        let settled_at = req
            .bar_settlements
            .get(&candle.ts)
            .copied()
            .map(Ok)
            .unwrap_or_else(|| super::data_loader::bar_available_at(req, candle.ts))?;
        self.settled_at = settled_at;
        // U8: domestic stored minutes use interval-end labels; US minutes use
        // interval-start labels. Both clocks use the bar end, without calendar proof.
        let local_minutes = self
            .session_definition
            .and_then(|definition| definition.local_minutes(settled_at).ok());
        let submission_date = super::data_loader::bar_trading_date(req, candle.ts)?;
        if submission_date != self.daily_date {
            self.daily_date = submission_date;
            self.daily_buys = 0;
        }
        self.bar = Some(BarState { candle, close, candle_day, local_minutes, filled_qty: 0, ran_intraday_exit: false });
        Ok(StepOutcome::Stepped)
    }

    /// 이 봉 시가에 체결할 대기 주문·전략 지정가/스톱 주문(`O1`)과 `intraday_hl` 보호 청산 판정.
    /// `side` 는 공유 현금 원장이 매도(`Sells`)를 먼저, 대기 매수(`Buys`)를 나중에 처리하려고 나눈다.
    /// 대기 매수가 있는 종목의 장중 청산은 매수 체결 뒤에 한 번만 판정한다(체결 뒤 평균단가 기준).
    pub(super) fn open_fills(
        &mut self,
        cash: &mut f64,
        shared: Option<SharedContext>,
        side: OpenSide,
    ) -> Result<(), String> {
        if !self.has_open_phase() {
            return Ok(());
        }
        let Some(mut bar) = self.bar.take() else { return Ok(()) };
        let candles = self.candles;
        let candle = bar.candle;
        let history_before = &candles[..self.cur_index];
        let others_value = shared.map_or(0.0, |ctx| ctx.others_value);
        let run_sells = matches!(side, OpenSide::Both | OpenSide::Sells);
        let run_buys = matches!(side, OpenSide::Both | OpenSide::Buys);
        let pending_buy = matches!(self.pending.as_ref().map(|order| &order.action), Some(Action::Buy));
        let strategy_order_buy = matches!(self.strategy_order.as_ref().map(|order| &order.intent.action), Some(Action::Buy));
        if run_sells {
            // O1 + B1: intraday_hl 에서 이미 보유 중이고 대기 전략 주문이 있으면,
            // 보호 청산(손절 우선)을 먼저 판정하고 포지션이 닫히면 대기 주문을 폐기한다.
            if self.req.fill_model == "intraday_hl" && self.position_qty > 0 && self.strategy_order.is_some() {
                crate::graph_runtime::state::sync_account_equity(
                    &mut self.row,
                    Some(*cash + self.position_qty as f64 * candle.open + others_value),
                );
                self.intraday_exit(&mut bar, history_before, cash)?;
                bar.ran_intraday_exit = true;
                if self.position_qty == 0 {
                    self.strategy_order = None;
                }
            }
            // O1: 대기 전략 매도는 매수 단계(Pass 2) 전에 처리해 슬롯·현금을 회수한다.
            if !strategy_order_buy {
                if let Some(order) = self.strategy_order.take() {
                    self.try_fill_strategy_order(&mut bar, order, history_before, cash, others_value, shared)?;
                }
            }
            if self.is_deferred() && !pending_buy {
                if let Some(order) = self.pending.take() {
                    self.fill_pending(&mut bar, order, history_before, cash, others_value, shared)?;
                }
                if self.req.fill_model == "intraday_hl" && !bar.ran_intraday_exit && !strategy_order_buy {
                    if self.position_qty > 0 {
                        crate::graph_runtime::state::sync_account_equity(
                            &mut self.row,
                            Some(*cash + self.position_qty as f64 * candle.open + others_value),
                        );
                    }
                    self.intraday_exit(&mut bar, history_before, cash)?;
                    bar.ran_intraday_exit = true;
                }
            }
        }
        if run_buys {
            let held_before_buy = self.position_qty > 0;
            // O1: 대기 전략 매수는 R3 buy_gate 가 설정된 매수 단계에서 고저 터치를 판정한다.
            if strategy_order_buy {
                if let Some(order) = self.strategy_order.take() {
                    self.try_fill_strategy_order(&mut bar, order, history_before, cash, others_value, shared)?;
                }
            }
            // 장중 지정가·스톱으로 방금 진입한 봉에서는 시가(candle.open)가 이미 진입 전 과거이므로
            // intraday_hl 의 시가 갭·동봉 고저 청산을 적용하지 않는다(시간 역전 체결 방지).
            let strategy_order_fresh_entry = !held_before_buy && self.position_qty > 0;
            if self.is_deferred() && pending_buy {
                if let Some(order) = self.pending.take() {
                    self.fill_pending(&mut bar, order, history_before, cash, others_value, shared)?;
                }
            }
            if self.req.fill_model == "intraday_hl" && !bar.ran_intraday_exit && !strategy_order_fresh_entry {
                // equity_pct 손절·R배수 익절의 분모는 이 봉 시가 기준 총자산이어야 한다
                // (진입 봉은 아직 한 번도 동기화되지 않았고, 보유 봉은 전일 종가 값이다).
                if self.position_qty > 0 {
                    crate::graph_runtime::state::sync_account_equity(
                        &mut self.row,
                        Some(*cash + self.position_qty as f64 * candle.open + others_value),
                    );
                }
                self.intraday_exit(&mut bar, history_before, cash)?;
                bar.ran_intraday_exit = true;
            }
        }
        self.bar = Some(bar);
        Ok(())
    }

    /// 한 봉을 처리한다(독립 슬리브·단일 종목·시험용). `shared` 가 있으면 공유 현금 포트폴리오 문맥(총자산 기준
    /// 사이징, `Full` 진입의 종목당 상한)을 쓰고, 없으면 독립 슬리브 문맥이다.
    pub(super) fn step(
        &mut self,
        index: usize,
        cash: &mut f64,
        shared: Option<SharedContext>,
    ) -> Result<StepOutcome, String> {
        let outcome = self.prepare_bar(index)?;
        if outcome != StepOutcome::Stepped {
            return Ok(outcome);
        }
        self.open_fills(cash, shared, OpenSide::Both)?;
        self.mark_close();
        self.evaluate(cash, shared, false)?;
        Ok(StepOutcome::Stepped)
    }

    /// 현재 봉의 신호를 평가하고 매도·지연 주문·(`hold_buys` 가 아니면) 매수를 처리한다.
    /// `hold_buys` 이면 종가 매수 신호는 `execute_held_buy`(Pass 2)로 미룬다.
    pub(super) fn evaluate(
        &mut self,
        cash: &mut f64,
        shared: Option<SharedContext>,
        hold_buys: bool,
    ) -> Result<(), String> {
        let Some(mut bar) = self.bar.take() else { return Ok(()) };
        let candles = self.candles;
        let symbol = self.symbol;
        let req = self.req;
        let candle_interval = self.candle_interval;
        let scale = self.scale;
        let index = self.cur_index;
        let candle = bar.candle;
        let close = bar.close;
        let candle_day = bar.candle_day.clone();
        let local_minutes = bar.local_minutes;
        let settled_at = self.settled_at;
        let book = self.book_at(candle.ts);
        let others_value = shared.map_or(0.0, |ctx| ctx.others_value);
        // 신호가 난 봉의 종가에 체결한다 — LEAN 과 같은 타이밍이다.
        //
        // 한때 "확정 종가를 보고 그 종가에 사는 건 look-ahead" 라고 보고 한 봉 뒤로
        // 미뤄봤으나, **측정 결과 교차 일치가 4/10 → 2/10 으로 악화**됐다. LEAN 은
        // 커스텀 데이터 + AlwaysOpen 거래시간에서 봉 종료 시점에 `OnData` 를 받고 그
        // 가격으로 체결하므로, 이연하면 오히려 두 엔진이 갈린다.
        //
        // 국장 종가 단일가(15:20~15:30)를 쓰면 종가 체결은 실제로 가능하다. 다만
        // 확정 전에 주문해야 하므로 낙관 편향은 남는다 — 그건 두 엔진 공통이라
        // 비교에는 영향이 없다.
        let history = &candles[..=index];
        let fundamentals = crate::backtester::point_in_time_features(self.feature_rows, settled_at);
        let deferred = self.is_deferred();
        if self.position_qty > 0 {
            // U3: the in-position peak advances from the completed bar's high.
            let bar_high = if candle.high.is_finite() { candle.high.max(close) } else { close };
            self.row.strategy_peak_price = Some(
                self.row.strategy_peak_price.map(|value| value.max(bar_high)).unwrap_or(bar_high),
            );
            self.row.strategy_trough_price = Some(
                self.row.strategy_trough_price.map(|value| value.min(close)).unwrap_or(close),
            );
            sync_builtin_state_from_price(&mut self.row, Some(close));
            // `equity_pct` 손절의 분모. 매 봉 갱신해야 계좌가 커지면 허용 손실액도
            // 같이 커진다. 공유 원장에서는 포트폴리오 전체 평가액이다.
            crate::graph_runtime::state::sync_account_equity(
                &mut self.row,
                Some(*cash + self.position_qty as f64 * close + others_value),
            );
        } else {
            sync_builtin_state_from_price(&mut self.row, None);
        }
        let regime = self.regimes.as_ref().map(|r| r[index]);
        let bull = regime.and_then(|r| r.bull);
        let protect_outcome = protection::on_bar(
            &self.protect_config,
            &mut self.protect_state,
            LedgerView { qty: self.position_qty, cost: self.position_cost, scale },
            BarInput {
                ts: candle.ts,
                settled_at,
                high: candle.high,
                close,
                bull,
                atr: self.protect_atr.as_ref().and_then(|atr| atr[index]),
            },
        );
        #[cfg(not(test))]
        let _ = &protect_outcome;
        #[cfg(test)]
        let raw_signal = raw_strategy_signal(self.graph_plan, &self.row, history, self.series_context, &fundamentals);
        #[cfg(test)]
        let trades_before = self.stats.trades.len();
        let mut blocked = None::<&str>;
        let mut graph_post_fill_state_updates = BTreeMap::new();
        let mut graph_size = GraphOrderSize::Full;
        let mut graph_position_adjustment = false;
        let graph_plan = self.graph_plan;
        let priority_exit = graph_plan.and_then(|plan|
            plan.risk.policy.priority_exit(self.position_qty, close, local_minutes));
        let protection_exit = self.protect_state.latch_reason
            .filter(|_| self.protect_state.latched && self.position_qty > 0)
            .map(|r| r.as_str());
        let forced_reason = priority_exit.or(protection_exit);
        let mut signal = if let Some(reason) = forced_reason {
            strategy::SignalResult { code:symbol.into(), name:symbol.into(), action:Action::Sell, strength:-1.0, reason:reason.into() }
        } else if let Some(plan) = graph_plan {
            let session_definition = self.session_definition;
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
                    &self.row,
                    history,
                    self.series_context,
                    &fundamentals,
                    context,
                )
            } else {
                // Private unit callers predating N2 have no wire request to
                // validate. The HTTP product path rejects an absent session.
                evaluate_graph_plan_with_context(plan, &self.row, history, self.series_context, &fundamentals)
            }
            .map_err(|err| format!("GRAPH_RUNTIME_ERROR: {symbol} {candle_day}: {err}"))?;
            if !graph_signal.immediate_state_updates.is_empty() {
                apply_graph_state_updates(&mut self.row, &graph_signal.immediate_state_updates);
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
            strategy::evaluate(symbol, history, self.buy, self.sell)
        };
        let full_risk_exit = matches!(signal.reason.as_str(), "STOP_LOSS" | "BREAK_EVEN" | "TRAILING_STOP" | "TIME_STOP" | "TIME_WINDOW_GUARD");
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
        if matches!(signal.action, Action::Buy) && !self.order_window_open(candle.ts) {
            signal.action = Action::Hold;
        }
        if matches!(signal.action, Action::Buy) && !self.entry_allowed {
            signal.action = Action::Hold;
        }
        // ROAD-BT-5: an official terminal observation plus absence from the
        // current LS master is an explicit portfolio event.  Never carry the
        // stale last price beyond that day; liquidate an existing position and
        // refuse a fresh same-day entry.  Ordinary backtests still preserve the
        // legacy "open position stays valued" contract at the requested end.
        let terminal_liquidation = self.terminal_day.as_deref() == Some(candle_day.as_str());
        if terminal_liquidation {
            signal.action = if self.position_qty > 0 {
                Action::Sell
            } else {
                Action::Hold
            };
            // 같은 봉의 STOP_LOSS 와 섞이지 않도록 사유를 명시한다. 시가 갭 체결은
            // STOP_LOSS 사유에만 허용되므로, 상장폐지 청산은 종가 기준이다.
            if matches!(signal.action, Action::Sell) {
                signal.reason = "TERMINAL_LIQUIDATION".into();
            }
            graph_size = GraphOrderSize::Full;
            graph_position_adjustment = false;
        }

        if matches!(signal.action, Action::Buy) {
            if self.protect_state.latched { signal.action = Action::Hold; }
            else if self.daily_limit.is_some_and(|limit| self.daily_buys >= limit) {
                signal.action = Action::Hold;
                blocked = Some("DAILY_BUY_LIMIT");
            }
        }
        let intent = OrderIntent {
            action: signal.action.clone(),
            reason: signal.reason.clone(),
            size: graph_size,
            adjustment: graph_position_adjustment,
            post_fill: graph_post_fill_state_updates,
            full_risk_exit,
            skip_bull_sell: forced_reason.is_some() || full_risk_exit || terminal_liquidation,
            bull,
            fill_price: None,
            no_slippage: false,
        };
        // O1: 보호 청산·상장폐지 청산은 전략 주문 유형에 막히거나 미뤄지지 않고 위의 즉시/지연 경로로
        // 처리된다. 같은 봉의 보호 청산이나 반대 신호는 미체결 대기 주문을 취소한다.
        let general_signal = forced_reason.is_none() && !full_risk_exit && !terminal_liquidation;
        if let Some(pending) = self.strategy_order.as_ref() {
            let opposite = matches!(
                (&pending.intent.action, &intent.action),
                (Action::Buy, Action::Sell) | (Action::Sell, Action::Buy)
            );
            if !general_signal || opposite {
                self.strategy_order = None;
            }
        }
        let strategy_rule = graph_plan.and_then(|plan| plan.order).filter(|_| general_signal);
        if let Some(rule) = strategy_rule {
            let is_buy = matches!(intent.action, Action::Buy);
            let queued = match intent.action {
                Action::Buy => close > 0.0 && (self.position_qty == 0 || intent.adjustment),
                Action::Sell => self.position_qty > 0 && close > 0.0,
                Action::Hold => false,
            };
            if queued {
                let day_for_tick = candle_day.clone();
                let target = strategy_order_target(&rule, close, is_buy, &|price| self.order_tick(&day_for_tick, price))?;
                if let Some(target) = target {
                    self.strategy_order = Some(PendingStrategyOrder {
                        intent,
                        kind: rule.kind,
                        target,
                        // 일봉 이상에서는 거래일이 봉마다 바뀌므로 DAY 는 BAR(다음 1봉 유효)와 같다.
                        day: rule.day && self.candle_interval.is_intraday(),
                        signal_day: candle_day.clone(),
                    });
                }
            }
        } else if deferred && !terminal_liquidation {
            // 다음 봉 시가에 체결한다. 보유·평탄 조건은 체결 시점에 다시 본다.
            let queued = match intent.action {
                Action::Buy => close > 0.0 && (self.position_qty == 0 || intent.adjustment),
                Action::Sell => self.position_qty > 0 && close > 0.0,
                Action::Hold => false,
            };
            if queued {
                self.pending = Some(intent);
            }
        } else {
            // Priority exits use the current completed-bar close; an ordinary
            // stop's earlier opening gap cannot price them. Only a STOP_LOSS
            // exit may fill at the bar's open when it gapped through the stop.
            let stop_reference = graph_plan
                .filter(|_| priority_exit.is_none() && signal.reason == "STOP_LOSS")
                .and_then(|plan| {
                    let entry = self.row.strategy_avg_entry_price?;
                    if let Some(rule) = plan.risk.stop_loss_atr {
                        let atr = self.row.graph_state
                            .get(crate::graph_runtime::state::STATE_ENTRY_ATR)
                            .and_then(|v| v.as_f64())
                            .filter(|a| a.is_finite() && *a > 0.0)?;
                        return Some(entry - atr * rule.multiplier);
                    }
                    let pct = plan.risk.stop_loss_pct.filter(|pct| pct.is_finite() && *pct > 0.0)?;
                    match plan.risk.stop_loss_basis {
                        crate::graph_runtime::model::StopLossBasis::EntryPct => Some(entry * (1.0 - pct / 100.0)),
                        // 계좌 손실 한도: 손실액이 총자산의 N% 에 닿는 가격(interpreter 와 같은 식).
                        crate::graph_runtime::model::StopLossBasis::EquityPct => {
                            let equity = self.row.graph_state
                                .get("account_equity").and_then(|v| v.as_f64())
                                .filter(|v| v.is_finite() && *v > 0.0)?;
                            (self.position_qty > 0)
                                .then(|| entry - equity * pct / 100.0 / self.position_qty as f64)
                        }
                    }
                })
                .filter(|stop| candle.open.is_finite() && candle.open > 0.0 && candle.open < *stop)
                .map(|_| candle.open)
                .unwrap_or(close);
            let mut intent = intent;
            if hold_buys && matches!(intent.action, Action::Buy) {
                // 공유 현금 원장: 모든 종목의 매도가 끝난 뒤(Pass 2) 같은 종가로 체결한다.
                self.held_buy = Some(intent);
            } else {
                self.place_order(&mut bar, &mut intent, close, stop_reference, book, history, cash, others_value, shared)?;
            }
        }
        #[cfg(test)]
        {
            use serde_json::json;
            let order = self.stats.trades.get(trades_before).map(|trade| {
                let reason = if forced_reason.is_some() || full_risk_exit { trade.reason.as_str() }
                    else if trade.direction == "Buy" { if graph_position_adjustment { "SCALE_IN" } else { "ENTRY" } }
                    else if graph_position_adjustment { "SCALE_OUT" } else { "GENERAL_SELL" };
                json!({"side": if trade.direction == "Buy" {"BUY"} else {"SELL"}, "qty":trade.quantity, "reason":reason})
            });
            let mut trace = json!({"bar":index,"ts":candle.ts,"close":close,
                "bull": if self.protect_config.regime.is_none() { serde_json::Value::Null } else { bull.map_or(json!("not_ready"), |b| json!(b)) },
                "protect":{"peak":protect_outcome.peak,"trail_armed":protect_outcome.trail_armed,"protect_armed":protect_outcome.protect_armed,
                    "trail_line":protect_outcome.trail_line,"protect_line":protect_outcome.protect_line,"L":protect_outcome.exit_level,
                    "L_source":protect_outcome.exit_level_source,"latched":protect_outcome.latched},
                "signal":raw_signal,"order":order,"blocked":blocked,
                "after":{"qty":self.position_qty,"cost":self.position_cost,"avg":LedgerView{qty:self.position_qty,cost:self.position_cost,scale}.average(),"protect_peak":self.protect_state.peak},
                "daily_buys": self.daily_limit.map(|_| self.daily_buys)});
            if let Some(regime) = regime {
                trace["regime_inputs"] = json!({"rsi":regime.rsi,"rsi_min_lookback":regime.rsi_min_lookback,"ema":regime.ema});
            }
            self.stats.trace.push(trace);
        }
        #[cfg(not(test))]
        let _ = blocked;
        self.bar = Some(bar);
        Ok(())
    }

    /// Pass 2: 매도 단계에서 미뤄 둔 현재 봉 종가 매수 신호를 체결한다. 서킷브레이커·보유 종목 수·현금 유보는
    /// 호출 직전에 원장이 `set_buy_gate` 로 알려 준 값을 쓴다.
    pub(super) fn execute_held_buy(&mut self, cash: &mut f64, shared: Option<SharedContext>) -> Result<(), String> {
        let Some(mut intent) = self.held_buy.take() else { return Ok(()) };
        let Some(mut bar) = self.bar.take() else { return Ok(()) };
        let candles = self.candles;
        let candle = candles[self.cur_index];
        let close = candle.close.max(0.0);
        let book = self.book_at(candle.ts);
        let history = &candles[..=self.cur_index];
        let others_value = shared.map_or(0.0, |ctx| ctx.others_value);
        self.place_order(&mut bar, &mut intent, close, close, book, history, cash, others_value, shared)?;
        self.bar = Some(bar);
        Ok(())
    }

    /// 리밸런싱 대상 판정: 이 시각에 봉을 처리했고 아직 진행 중인 종목.
    fn rebalance_bar(&self, ts: i64) -> Option<&BarState> {
        if self.done {
            return None;
        }
        self.bar.as_ref().filter(|bar| bar.candle.ts == ts && bar.close > 0.0)
    }

    pub(super) fn mark_units(&self) -> i64 {
        ledger_price(self.last_close, self.scale)
    }

    /// 보유 중이고 이 시각 봉이 있을 때, 평가액이 목표를 1주 이상 넘는 만큼 매도한다.
    pub(super) fn rebalance_sell(&mut self, ts: i64, target_units: i128, cash: &mut f64) -> Result<(), String> {
        let Some(mut bar) = self.rebalance_bar(ts).cloned() else { return Ok(()) };
        if self.position_qty <= 0 {
            return Ok(());
        }
        let mark = i128::from(ledger_price(bar.close, self.scale));
        if mark <= 0 {
            return Ok(());
        }
        let excess = i128::from(self.position_qty) * mark - target_units;
        let qty = ((excess / mark) as i64).min(self.position_qty);
        if qty < 1 {
            return Ok(());
        }
        if let Some((qty, price)) = self.finalize_sell(&bar, qty, bar.close)? {
            let mut none = BTreeMap::new();
            self.apply_sell(&mut bar, qty, price, "REBALANCE_SELL", &mut none, cash)?;
        }
        self.bar = Some(bar);
        Ok(())
    }

    pub(super) fn set_entry_allowed(&mut self, allowed: bool) {
        self.entry_allowed = allowed;
    }

    pub(super) fn entry_allowed(&self) -> bool {
        self.entry_allowed
    }

    /// BT #82-B: sells the whole position of a symbol that left the dynamic
    /// universe. A fill limited by the participation cap leaves a residual that
    /// the next rebalance retries.
    pub(super) fn universe_exit_sell(&mut self, ts: i64, cash: &mut f64) -> Result<(), String> {
        let Some(mut bar) = self.rebalance_bar(ts).cloned() else { return Ok(()) };
        if self.position_qty <= 0 {
            return Ok(());
        }
        if let Some((qty, price)) = self.finalize_sell(&bar, self.position_qty, bar.close)? {
            let mut none = BTreeMap::new();
            self.apply_sell(&mut bar, qty, price, "UNIVERSE_EXIT", &mut none, cash)?;
        }
        self.bar = Some(bar);
        Ok(())
    }

    /// 보유 중이고 금지 조건(보호 래치·상장폐지·진입창 밖·`max_position_size`)에
    /// 걸리지 않을 때, 평가액이 목표에 1주 이상 모자란 만큼 추가 매수한다.
    pub(super) fn rebalance_buy(
        &mut self,
        ts: i64,
        target_units: i128,
        cash: &mut f64,
        total_equity: f64,
    ) -> Result<(), String> {
        let Some(mut bar) = self.rebalance_bar(ts).cloned() else { return Ok(()) };
        if self.position_qty <= 0 || self.protect_state.latched || !self.entry_allowed || !self.order_window_open(ts) {
            return Ok(());
        }
        // R3: 서킷브레이커가 발동 중이면 리밸런싱 매수도 막는다(매도는 위험 축소라 항상 허용).
        if self.buy_gate.is_some_and(|gate| gate.entries_blocked) {
            self.stats.risk.circuit_breaker += 1;
            return Ok(());
        }
        if self.terminal_day.as_deref().is_some_and(|terminal| bar.candle_day.as_str() >= terminal) {
            return Ok(());
        }
        if self.daily_limit.is_some_and(|limit| self.daily_buys >= limit) {
            return Ok(());
        }
        if let Some(plan) = self.graph_plan {
            if (plan.risk.policy.entry_after.is_some() || plan.risk.policy.entry_before.is_some())
                && bar.local_minutes.is_none_or(|minutes| !plan.risk.policy.entry_open(minutes))
            {
                return Ok(());
            }
        }
        let scale = self.scale;
        let mark = i128::from(ledger_price(bar.close, scale));
        if mark <= 0 {
            return Ok(());
        }
        let reference_price = if self.req.fill_model == "order_book" {
            match self.book_at(ts).and_then(|snapshot| book_fill(&snapshot.asks, 1, true).map(|(_, price)| price)) {
                Some(price) => price,
                None => {
                    self.stats.missing_book_snapshot_signals += 1;
                    return Ok(());
                }
            }
        } else {
            let tick = self.fill_tick(&bar.candle_day, bar.close)?;
            market_fill_price(bar.close, self.req.slippage, true, self.req.is_us(), tick)
        };
        let fill = ledger_price(reference_price, scale) as f64 / scale as f64;
        let unit_cost = fill * (1.0 + self.req.commission_rate_for(self.symbol)?);
        if unit_cost <= 0.0 {
            return Ok(());
        }
        let deficit = target_units - i128::from(self.position_qty) * mark;
        let mut qty = ((deficit / mark) as i64).min((*cash / unit_cost).floor() as i64);
        if let Some(cap) = self.graph_plan.and_then(|p| p.risk.policy.max_position_size) {
            let remaining = (total_equity * cap - self.position_qty as f64 * bar.close).max(0.0);
            qty = qty.min((remaining / unit_cost).floor().max(0.0) as i64);
        }
        let mut cash_limit = *cash;
        if let Some(gate) = self.buy_gate.filter(|gate| gate.reserve_cash > 0.0) {
            cash_limit = (*cash - gate.reserve_cash).max(0.0);
            let spendable_qty = (cash_limit / unit_cost).floor() as i64;
            if qty > spendable_qty {
                qty = spendable_qty;
                self.stats.risk.min_cash_reserve += 1;
            }
        }
        if qty < 1 {
            return Ok(());
        }
        if let Some((qty, price)) = self.finalize_buy(&bar, qty, cash_limit, reference_price)? {
            let none = BTreeMap::new();
            self.apply_buy(&mut bar, qty, price, "REBALANCE_BUY", &none, cash, false)?;
        }
        self.bar = Some(bar);
        Ok(())
    }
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
) -> Result<(BTreeMap<i64, f64>, SymbolStats), String> {
    let mut sim = SymbolSim::new(
        symbol, candles, buy, sell, graph_plan, series_context, session_definition, req, candle_interval,
    );
    let mut cash = initial_cash;
    let mut curve = BTreeMap::new();
    for index in 0..candles.len() {
        match sim.step(index, &mut cash, None)? {
            StepOutcome::Done => break,
            StepOutcome::Skipped => continue,
            StepOutcome::Stepped => {}
        }
        let candle = candles[index];
        let equity = cash + sim.position_qty as f64 * candle.close.max(0.0);
        curve.insert(curve_epoch_key(candle.ts, candle_interval), equity);
    }

    // 기간 종료 시 잔여 포지션은 **청산하지 않는다.**
    //
    // 종전에는 마지막 종가로 강제 청산해 거래 내역에 가짜 매도를 남기고
    // 거래세까지 물렸다. 실제로 일어나지 않은 거래이고, LEAN 은 포지션을 들고
    // 끝내며 평가금액으로만 반영한다 — 그래서 같은 전략인데 Rust 만 거래가
    // 한 건 더 잡혀 두 엔진 비교가 막혔다.
    //
    // 위 루프가 봉마다 `cash + 잔여수량 × 종가` 를 곡선에 넣으므로 미청산
    // 포지션의 평가금액은 이미 `final_capital` 에 들어 있다.
    sim.stats.open_position = sim.open_position_summary();
    Ok((curve, sim.stats))
}

/// 반올림 전 정수 원장 회계 점검용 스냅샷(`B5-4`).
#[derive(Debug, Clone, Default)]
pub(super) struct LedgerAudit {
    pub initial_cash_units: i128,
    pub final_cash_units: i128,
    pub realized_net_pnl_units: i128,
    /// 종목별 `(수량, 평가 단가 단위, 잔여 원가 단위)`.
    pub holdings: Vec<(i64, i64, i64)>,
}

impl LedgerAudit {
    /// `final_cash + Σ qty·mark - (initial + Σ realized + Σ (qty·mark - cost))`. 항상 0 이어야 한다.
    pub(super) fn residual(&self) -> i128 {
        let marked: i128 = self.holdings.iter().map(|(qty, mark, _)| i128::from(*qty) * i128::from(*mark)).sum();
        let unrealized: i128 = self
            .holdings
            .iter()
            .map(|(qty, mark, cost)| i128::from(*qty) * i128::from(*mark) - i128::from(*cost))
            .sum();
        (self.final_cash_units + marked)
            - (self.initial_cash_units + self.realized_net_pnl_units + unrealized)
    }
}

pub(super) struct LedgerOutcome {
    pub curve: BTreeMap<i64, f64>,
    /// `req.symbols` 순서의 종목별 통계.
    pub stats: Vec<SymbolStats>,
    pub audit: LedgerAudit,
    /// 포트폴리오 위험 규칙이 켜진 실행에만 있는 진단(서킷브레이커 발동·차단 건수).
    pub risk: Option<PortfolioRiskSummary>,
}

fn others_value(sims: &[SymbolSim<'_>], index: usize) -> f64 {
    sims.iter()
        .enumerate()
        .filter(|(j, _)| *j != index)
        .map(|(_, sim)| sim.position_qty as f64 * sim.last_close)
        .sum()
}

fn marked_equity(sims: &[SymbolSim<'_>], cash_units: i128, scale: i64) -> f64 {
    cash_units as f64 / scale as f64 + sims.iter().map(|sim| sim.position_qty as f64 * sim.last_close).sum::<f64>()
}

fn open_position_count(sims: &[SymbolSim<'_>]) -> usize {
    sims.iter().filter(|sim| sim.position_qty > 0).count()
}

/// 공유 현금 원장이 종목 시뮬레이터에게 매수 직전 포트폴리오 상태(서킷브레이커·보유 종목 수·유보 현금)를 알린다.
fn arm_buy_gate(sims: &mut [SymbolSim<'_>], index: usize, risk: Option<&RiskLedger>) {
    let gate = risk.map(|ledger| ledger.gate(open_position_count(sims)));
    sims[index].set_buy_gate(gate);
}

/// 한 타임스텝을 결정적 2패스로 처리한다(WTS 의 매도 → 매수 순서와 같다).
///
/// 1. (지연 체결 모델) 시가: 대기 매도 체결 → 서킷브레이커 갱신 → 대기 매수 체결.
/// 2. 종가: 모든 종목의 신호 평가·청산·매도 체결(Pass 1) → 마크투마켓 평가액으로 서킷브레이커 갱신 →
///    `req.symbols` 순서대로 신규 진입·추가 매수 체결(Pass 2). 매도로 비운 현금과 보유 슬롯은 같은 봉의
///    Pass 2 에서 바로 쓴다.
///
/// `slots` 는 `Full` 진입의 종목당 평가액 상한(총자산 ÷ `slots`)이다.
#[allow(clippy::too_many_arguments)]
fn run_timestep(
    sims: &mut [SymbolSim<'_>],
    ts: i64,
    cash_units: &mut i128,
    slots: usize,
    scale: i64,
    is_us: bool,
    candle_interval: CandleInterval,
    mut risk: Option<&mut RiskLedger>,
) -> Result<(), String> {
    let n = sims.len();
    let to_cash = |units: i128| units as f64 / scale as f64;
    let mut active = Vec::with_capacity(n);
    for i in 0..n {
        let Some(index) = sims[i].index_at(ts) else { continue };
        if sims[i].is_done() {
            continue;
        }
        if sims[i].prepare_bar(index)? == StepOutcome::Stepped {
            active.push(i);
        }
    }
    let trading_date = match risk {
        Some(_) => Some(portfolio_risk::session_trading_date(is_us, candle_interval, ts)?),
        None => None,
    };
    let ctx = |sims: &[SymbolSim<'_>], i: usize| Some(SharedContext { others_value: others_value(sims, i), symbol_count: slots });
    if sims.iter().any(|sim| sim.has_open_phase()) {
        for &i in &active {
            let mut cash = to_cash(*cash_units);
            let shared = ctx(sims, i);
            sims[i].open_fills(&mut cash, shared, OpenSide::Sells)?;
            *cash_units += sims[i].take_cash_delta_units();
        }
        // 시가 시점의 평가액은 직전 확정 종가 기준이다(아직 이 봉 종가를 반영하지 않는다).
        if let (Some(ledger), Some(date)) = (risk.as_deref_mut(), trading_date.as_deref()) {
            let equity = marked_equity(sims, *cash_units, scale);
            ledger.refresh(date, equity);
            ledger.begin_buy_phase(equity);
        }
        for &i in &active {
            arm_buy_gate(sims, i, risk.as_deref());
            let mut cash = to_cash(*cash_units);
            let shared = ctx(sims, i);
            sims[i].open_fills(&mut cash, shared, OpenSide::Buys)?;
            *cash_units += sims[i].take_cash_delta_units();
        }
    }
    for &i in &active {
        sims[i].mark_close();
    }
    // Pass 1: 신호 평가와 매도(보호·손절·익절·일반·상폐 청산). 종가 매수는 Pass 2 로 미룬다.
    for &i in &active {
        let mut cash = to_cash(*cash_units);
        let shared = ctx(sims, i);
        sims[i].evaluate(&mut cash, shared, true)?;
        *cash_units += sims[i].take_cash_delta_units();
    }
    if let (Some(ledger), Some(date)) = (risk.as_deref_mut(), trading_date.as_deref()) {
        let equity = marked_equity(sims, *cash_units, scale);
        ledger.refresh(date, equity);
        ledger.begin_buy_phase(equity);
    }
    // Pass 2: 종가 매수.
    for &i in &active {
        arm_buy_gate(sims, i, risk.as_deref());
        let mut cash = to_cash(*cash_units);
        let shared = ctx(sims, i);
        sims[i].execute_held_buy(&mut cash, shared)?;
        *cash_units += sims[i].take_cash_delta_units();
    }
    Ok(())
}

fn finish_risk(risk: Option<RiskLedger>, stats: &[SymbolStats]) -> Option<PortfolioRiskSummary> {
    risk.map(|mut ledger| {
        for stat in stats {
            ledger.add_counts(&stat.risk);
        }
        ledger.summary
    })
}

fn risk_ledger_for(graph_plan: Option<&RuntimeGraphPlan>, req: &RunRequest, scale: i64) -> Option<RiskLedger> {
    graph_plan
        .filter(|plan| plan.has_portfolio_risk_rules())
        .map(|plan| RiskLedger::new(&plan.risk.policy, req.initial_capital, scale))
}

/// 모든 종목이 단일 현금 풀을 공유하는 통합 타임스텝 원장(`equal_rebalance`·`shared_cash`).
/// 요청 구간 안 모든 종목 봉 시각의 합집합을 오름차순으로 돌고, 한 시각은 `run_timestep` 의 결정적 2패스
/// (매도 → 서킷브레이커 갱신 → 매수, 종목 순서는 `req.symbols`)로 처리한다. `every` 가 `Some` 이면
/// 리밸런싱 시점마다 매도 → 매수 2패스를 더 하고(`equal_rebalance`), `None` 이면 리밸런싱 없이 전략 신호로만
/// 매매한다(`shared_cash`).
#[allow(clippy::too_many_arguments)]
pub(super) fn run_portfolio_ledger<'a>(
    req: &'a RunRequest,
    candles_by_symbol: &'a std::collections::HashMap<String, Vec<Candle>>,
    buy: Option<&'a Condition>,
    sell: Option<&'a Condition>,
    graph_plan: Option<&'a RuntimeGraphPlan>,
    contexts: &[Option<&'a RuntimeSeriesContext>],
    session_definition: Option<&'a crate::session_evaluation::SessionDefinition>,
    candle_interval: CandleInterval,
    every: Option<usize>,
) -> Result<LedgerOutcome, String> {
    let scale = ledger_scale(req.is_us());
    let n = req.symbols.len();
    let mut sims: Vec<SymbolSim<'a>> = req
        .symbols
        .iter()
        .enumerate()
        .map(|(i, symbol)| {
            let candles = candles_by_symbol.get(symbol).map(Vec::as_slice).unwrap_or_default();
            SymbolSim::new(symbol, candles, buy, sell, graph_plan, contexts[i], session_definition, req, candle_interval)
        })
        .collect();
    let signal_start_ts = crate::backtester::data_loader::request_start_bound_ts(req).unwrap_or(i64::MIN);
    let timeline: std::collections::BTreeSet<i64> = sims
        .iter()
        .flat_map(|sim| sim.candles.iter().map(|c| c.ts))
        .filter(|ts| *ts >= signal_start_ts)
        .collect();
    let initial_cash_units = (req.initial_capital * scale as f64).round() as i128;
    let mut cash_units = initial_cash_units;
    let to_cash = |units: i128| units as f64 / scale as f64;
    let mut curve = BTreeMap::new();
    let mut risk = risk_ledger_for(graph_plan, req, scale);
    // 리밸런싱이 없는 공유 현금은 동시 보유 한도만큼의 슬롯으로 나눠 한 종목이 현금을 독식하지 못하게 한다.
    // 리밸런싱은 종전대로 종목 수로 나눈다.
    let slots = match every {
        Some(_) => n,
        None => graph_plan
            .and_then(|plan| plan.risk.policy.max_open_positions)
            .unwrap_or(n)
            .clamp(1, n.max(1)),
    };
    for (step_index, ts) in timeline.into_iter().enumerate() {
        run_timestep(&mut sims, ts, &mut cash_units, slots, scale, req.is_us(), candle_interval, risk.as_mut())?;
        if let Some(every) = every.filter(|_| step_index > 0 && n > 0) {
            if step_index % every.max(1) == 0 {
                let total_units = cash_units
                    + sims.iter().map(|sim| i128::from(sim.position_qty) * i128::from(sim.mark_units())).sum::<i128>();
                let target_units = total_units / n as i128;
                for i in 0..n {
                    let mut cash = to_cash(cash_units);
                    sims[i].rebalance_sell(ts, target_units, &mut cash)?;
                    cash_units += sims[i].take_cash_delta_units();
                }
                if let Some(ledger) = risk.as_mut() {
                    ledger.begin_buy_phase(marked_equity(&sims, cash_units, scale));
                }
                for i in 0..n {
                    arm_buy_gate(&mut sims, i, risk.as_ref());
                    let mut cash = to_cash(cash_units);
                    let total_equity = cash + sims.iter().map(|sim| sim.position_qty as f64 * sim.last_close).sum::<f64>();
                    sims[i].rebalance_buy(ts, target_units, &mut cash, total_equity)?;
                    cash_units += sims[i].take_cash_delta_units();
                }
            }
        }
        curve.insert(curve_epoch_key(ts, candle_interval), marked_equity(&sims, cash_units, scale));
    }
    let audit = LedgerAudit {
        initial_cash_units,
        final_cash_units: cash_units,
        realized_net_pnl_units: sims.iter().map(|sim| sim.realized_net_pnl_units).sum(),
        holdings: sims.iter().map(|sim| (sim.position_qty, sim.mark_units(), sim.position_cost)).collect(),
    };
    let stats: Vec<SymbolStats> = sims
        .into_iter()
        .map(|mut sim| {
            sim.stats.open_position = sim.open_position_summary();
            sim.stats
        })
        .collect();
    let risk = finish_risk(risk, &stats);
    Ok(LedgerOutcome { curve, stats, audit, risk })
}

/// BT #82-B dynamic-universe ledger. A separate path from `run_portfolio_ledger`
/// (the static `equal_rebalance` contract stays untouched) on the same `i128`
/// shared-cash accounting. On each rebalance bar the universe is re-screened
/// point-in-time (candles `<= ts`, membership proven for that date), entries are
/// allowed only for the selected symbols, removed symbols are sold in full, and
/// held selected symbols are rebalanced to equal weight. Unheld selected symbols
/// are never force-bought; the strategy decides entries.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_dynamic_ledger<'a>(
    req: &'a RunRequest,
    candles_by_symbol: &'a std::collections::HashMap<String, Vec<Candle>>,
    buy: Option<&'a Condition>,
    sell: Option<&'a Condition>,
    graph_plan: Option<&'a RuntimeGraphPlan>,
    contexts: &[Option<&'a RuntimeSeriesContext>],
    session_definition: Option<&'a crate::session_evaluation::SessionDefinition>,
    candle_interval: CandleInterval,
    config: &super::dynamic_universe::DynamicUniverseConfig,
) -> Result<(LedgerOutcome, Vec<super::dynamic_universe::RebalanceEvent>), String> {
    use super::dynamic_universe::{is_rebalance_bar, select_universe, RebalanceEvent};
    let member = req
        .dynamic_membership
        .as_ref()
        .map(|handle| handle.check.clone())
        .ok_or_else(|| "PIT_MEMBERSHIP_UNPROVEN: dynamic universe requires a membership proof".to_string())?;
    let scale = ledger_scale(req.is_us());
    let n = req.symbols.len();
    let mut sims: Vec<SymbolSim<'a>> = req
        .symbols
        .iter()
        .enumerate()
        .map(|(i, symbol)| {
            let candles = candles_by_symbol.get(symbol).map(Vec::as_slice).unwrap_or_default();
            SymbolSim::new(symbol, candles, buy, sell, graph_plan, contexts[i], session_definition, req, candle_interval)
        })
        .collect();
    // Nothing may be bought before the first screen decides the universe.
    for sim in sims.iter_mut() {
        sim.set_entry_allowed(false);
    }
    let pool: Vec<(&str, &[Candle])> = req
        .symbols
        .iter()
        .map(|symbol| (symbol.as_str(), candles_by_symbol.get(symbol).map(Vec::as_slice).unwrap_or_default()))
        .collect();
    let screen = config.screen_request();
    let signal_start_ts = crate::backtester::data_loader::request_start_bound_ts(req).unwrap_or(i64::MIN);
    let timeline: std::collections::BTreeSet<i64> = sims
        .iter()
        .flat_map(|sim| sim.candles.iter().map(|c| c.ts))
        .filter(|ts| *ts >= signal_start_ts)
        .collect();
    let initial_cash_units = (req.initial_capital * scale as f64).round() as i128;
    let mut cash_units = initial_cash_units;
    let to_cash = |units: i128| units as f64 / scale as f64;
    let mut curve = BTreeMap::new();
    let mut events: Vec<RebalanceEvent> = Vec::new();
    let mut risk = risk_ledger_for(graph_plan, req, scale);
    let mut selected: Vec<String> = Vec::new();
    let mut prev_ts: Option<i64> = None;
    for (step_index, ts) in timeline.into_iter().enumerate() {
        let rebalance_now = is_rebalance_bar(config, step_index, ts, prev_ts);
        prev_ts = Some(ts);
        if rebalance_now {
            if req.cancel_token.as_ref().is_some_and(|t| t.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(super::BACKTEST_CANCELLED.to_string());
            }
            let (next, matched) = select_universe(config, &screen, &pool, &member, ts);
            let sorted = |mut v: Vec<String>| { v.sort(); v };
            let added = sorted(next.iter().filter(|s| !selected.contains(s)).cloned().collect());
            let removed = sorted(selected.iter().filter(|s| !next.contains(s)).cloned().collect());
            let kept = sorted(next.iter().filter(|s| selected.contains(s)).cloned().collect());
            for (sim, symbol) in sims.iter_mut().zip(&req.symbols) {
                sim.set_entry_allowed(next.contains(symbol));
            }
            let date = chrono::DateTime::from_timestamp(ts, 0).map(|t| t.date_naive().to_string()).unwrap_or_default();
            events.push(RebalanceEvent { date, ts, selected: next.clone(), added, removed, kept, matched });
            selected = next;
        }
        let symbol_count = selected.len().max(1);
        run_timestep(&mut sims, ts, &mut cash_units, symbol_count, scale, req.is_us(), candle_interval, risk.as_mut())?;
        if rebalance_now {
            for i in 0..n {
                if !sims[i].entry_allowed() {
                    let mut cash = to_cash(cash_units);
                    sims[i].universe_exit_sell(ts, &mut cash)?;
                    cash_units += sims[i].take_cash_delta_units();
                }
            }
            if !selected.is_empty() {
                let total_units = cash_units
                    + sims.iter().map(|sim| i128::from(sim.position_qty) * i128::from(sim.mark_units())).sum::<i128>();
                let target_units = total_units / selected.len() as i128;
                for i in 0..n {
                    if sims[i].entry_allowed() {
                        let mut cash = to_cash(cash_units);
                        sims[i].rebalance_sell(ts, target_units, &mut cash)?;
                        cash_units += sims[i].take_cash_delta_units();
                    }
                }
                if let Some(ledger) = risk.as_mut() {
                    ledger.begin_buy_phase(marked_equity(&sims, cash_units, scale));
                }
                for i in 0..n {
                    if sims[i].entry_allowed() {
                        arm_buy_gate(&mut sims, i, risk.as_ref());
                        let mut cash = to_cash(cash_units);
                        let total_equity = cash + sims.iter().map(|sim| sim.position_qty as f64 * sim.last_close).sum::<f64>();
                        sims[i].rebalance_buy(ts, target_units, &mut cash, total_equity)?;
                        cash_units += sims[i].take_cash_delta_units();
                    }
                }
            }
        }
        let equity = to_cash(cash_units)
            + sims.iter().map(|sim| sim.position_qty as f64 * sim.last_close).sum::<f64>();
        curve.insert(curve_epoch_key(ts, candle_interval), equity);
    }
    let audit = LedgerAudit {
        initial_cash_units,
        final_cash_units: cash_units,
        realized_net_pnl_units: sims.iter().map(|sim| sim.realized_net_pnl_units).sum(),
        holdings: sims.iter().map(|sim| (sim.position_qty, sim.mark_units(), sim.position_cost)).collect(),
    };
    let stats: Vec<SymbolStats> = sims
        .into_iter()
        .map(|mut sim| {
            sim.stats.open_position = sim.open_position_summary();
            sim.stats
        })
        .collect();
    let risk = finish_risk(risk, &stats);
    Ok((LedgerOutcome { curve, stats, audit, risk }, events))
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

#[cfg(test)]
mod s2_ledger_tests {
    use super::*;
    use std::collections::HashMap;

    fn day(n: i64) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
            + n * 86_400
    }

    fn us_request(symbols: &[&str], capital: f64) -> RunRequest {
        RunRequest {
            market: "us".into(),
            interval: "1d".into(),
            symbols: symbols.iter().map(|s| s.to_string()).collect(),
            start_date: "2024-01-02".into(),
            end_date: "2024-01-31".into(),
            initial_capital: capital,
            ..Default::default()
        }
    }

    fn bars(prices: &[f64], volume: f64) -> Vec<Candle> {
        prices.iter().enumerate().map(|(i, p)| Candle::new(day(i as i64), *p, *p, *p, *p, volume)).collect()
    }

    fn condition(text: &str) -> Condition {
        crate::dsl::parse_condition(text, crate::dsl::Logic::And).unwrap()
    }

    /// 항상 사려는 종목(A, 상시 신호)과 신호 조건 밖 종목(B)을 섞은 공유 현금 원장.
    fn run_ledger(
        req: &RunRequest,
        data: Vec<(&str, Vec<Candle>)>,
        buy: &Condition,
        every: usize,
    ) -> LedgerOutcome {
        let map: HashMap<String, Vec<Candle>> = data.into_iter().map(|(s, c)| (s.to_string(), c)).collect();
        let contexts = vec![None; req.symbols.len()];
        run_portfolio_ledger(req, &map, Some(buy), None, None, &contexts, None, CandleInterval::Daily, Some(every)).unwrap()
    }

    #[test]
    fn b5_full_entry_cannot_swallow_the_shared_cash_and_ledger_identity_is_exact() {
        let req = us_request(&["AAA", "BBB"], 10_000.0);
        let buy = condition("close > 0");
        let out = run_ledger(
            &req,
            vec![
                ("AAA", bars(&[100.0, 100.0, 150.0, 150.0], 1e6)),
                ("BBB", bars(&[50.0, 50.0, 50.0, 50.0], 1e6)),
            ],
            &buy,
            2,
        );
        let trades = |symbol: &str, direction: &str| -> Vec<(i64, String)> {
            out.stats[if symbol == "AAA" { 0 } else { 1 }]
                .trades.iter().filter(|t| t.direction == direction).map(|t| (t.quantity, t.reason.clone())).collect()
        };
        // Rule 1: each symbol enters with its own half of the equity, not all of it.
        assert_eq!(trades("AAA", "Buy")[0].0, 50);
        assert_eq!(trades("BBB", "Buy")[0].0, 100);
        // Rule 2: day 2 rebalance sells A's excess and tops B up from the shared pool.
        // total = 50*150 + 100*50 = 12_500 -> target 6_250: A sells 8 (1_200 cash),
        // B can afford only 24 of the 25 missing shares.
        assert_eq!(trades("AAA", "Sell"), vec![(8, "REBALANCE_SELL".to_string())]);
        assert!(trades("BBB", "Buy").contains(&(24, "REBALANCE_BUY".to_string())));
        // Rule 4: exact integer identity.
        assert_eq!(out.audit.residual(), 0, "{:?}", out.audit);
        assert_eq!(out.audit.holdings[0].0, 42);
        assert_eq!(out.audit.holdings[1].0, 124);
    }

    #[test]
    fn b5_rebalance_never_forces_an_unheld_symbol_and_charges_enter_the_identity() {
        let mut req = us_request(&["AAA", "BBB"], 10_000.0);
        req.commission_rate = 0.001;
        req.tax_rate = 0.002;
        // BBB never satisfies `close < 120`, so it is never held.
        let buy = condition("close < 120");
        let out = run_ledger(
            &req,
            vec![
                ("AAA", bars(&[100.0, 100.0, 100.0, 110.0, 110.0], 1e6)),
                ("BBB", bars(&[130.0, 130.0, 130.0, 130.0, 130.0], 1e6)),
            ],
            &buy,
            1,
        );
        assert!(out.stats[1].trades.is_empty(), "unheld symbol must not be bought: {:?}", out.stats[1].trades);
        assert_eq!(out.audit.holdings[1].0, 0);
        // Half of the equity at most is invested in AAA (rule 1).
        assert!(out.stats[0].trades[0].quantity <= 50);
        // Sells pay fee + tax; the identity still closes to zero units.
        assert!(out.stats[0].trades.iter().any(|t| t.direction == "Sell" && t.fee > 0.0));
        assert_eq!(out.audit.residual(), 0, "{:?}", out.audit);
    }

    #[test]
    fn b5_same_bar_fill_consumes_the_participation_cap_before_a_rebalance_buy() {
        let mut req = us_request(&["AAA"], 10_000.0);
        req.max_volume_participation_pct = Some(50.0);
        let candles = bars(&[100.0], 100.0);
        let buy = condition("close > 0");
        let mut sim = SymbolSim::new("AAA", &candles, Some(&buy), None, None, None, None, &req, CandleInterval::Daily);
        let mut cash = 10_000.0;
        sim.step(0, &mut cash, Some(SharedContext { others_value: 0.0, symbol_count: 1 })).unwrap();
        assert_eq!(sim.position_qty, 50, "participation cap is 50% of 100 shares");
        // Remaining liquidity on that bar is 0, so a rebalance buy must not add more.
        sim.rebalance_buy(candles[0].ts, 10_000_i128 * 1, &mut cash, 10_000.0).unwrap();
        assert_eq!(sim.position_qty, 50);
    }

    #[test]
    fn b6_order_book_buy_shrinks_to_the_largest_affordable_quantity_and_seeds_peak_trough() {
        let mut req = us_request(&["AAA"], 1_000.0);
        req.fill_model = "order_book".into();
        let candles = bars(&[100.0], 1e6);
        let key = candle_time_key_for_market(candles[0].ts, CandleInterval::Daily, true);
        req.book_snapshots.insert(
            "AAA".into(),
            BTreeMap::from([(key, super::super::HistoricalBookSnapshot {
                asks: vec![
                    super::super::HistoricalBookLevel { price: 100.0, quantity: 3 },
                    super::super::HistoricalBookLevel { price: 150.0, quantity: 10 },
                ],
                ..Default::default()
            })]),
        );
        let buy = condition("close > 0");
        let mut sim = SymbolSim::new("AAA", &candles, Some(&buy), None, None, None, None, &req, CandleInterval::Daily);
        let mut cash = 1_000.0;
        sim.step(0, &mut cash, None).unwrap();
        // 3@100 + 4@150 = 900 fits; 8 shares would cost 1_050.
        assert_eq!(sim.position_qty, 7);
        assert!(cash >= 0.0 && cash < 150.0, "{cash}");
        assert_eq!(sim.row.strategy_peak_price, Some(100.0));
        assert_eq!(sim.row.strategy_trough_price, Some(100.0));
        assert_eq!(sim.stats.missing_book_snapshot_signals, 0);
    }

    #[test]
    fn b6_signal_bar_without_book_snapshot_is_counted() {
        let mut req = us_request(&["AAA"], 1_000.0);
        req.fill_model = "order_book".into();
        // A snapshot exists, but only for another bar's key.
        req.book_snapshots.insert("AAA".into(), BTreeMap::from([("other".to_string(), Default::default())]));
        let candles = bars(&[100.0], 1e6);
        let buy = condition("close > 0");
        let mut sim = SymbolSim::new("AAA", &candles, Some(&buy), None, None, None, None, &req, CandleInterval::Daily);
        let mut cash = 1_000.0;
        sim.step(0, &mut cash, None).unwrap();
        assert_eq!(sim.position_qty, 0);
        assert_eq!(sim.stats.missing_book_snapshot_signals, 1);
    }

    fn stop_plan(exit: &str) -> RuntimeGraphPlan {
        let yaml = format!(
            "version: '1.2'\nmetadata: {{name: gap}}\nstrategy:\n  id: gap\n  entry:\n    conditions:\n      - {{indicator: volume, operator: less_than, value: 1500}}\n  exit:\n    conditions:\n      - {{indicator: volume, operator: greater_than, value: {exit}}}\nrisk: {{stop_loss: {{enabled: true, percent: 5}}}}\n"
        );
        let doc = crate::parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) = crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), "1d", &Default::default(), "us").unwrap();
        plan.unwrap()
    }

    fn gap_bars(close1: f64, volume1: f64) -> Vec<Candle> {
        vec![
            Candle::new(day(0), 100.0, 100.0, 100.0, 100.0, 1000.0),
            Candle::new(day(1), 80.0, close1.max(80.0), 80.0_f64.min(close1), close1, volume1),
        ]
    }

    fn sell_trade(candles: &[Candle], plan: &RuntimeGraphPlan, req: &RunRequest) -> TradeInfo {
        let (_, stats) = run_single_symbol("AAA", 10_000.0, candles, None, None, Some(plan), None, None, req, CandleInterval::Daily).unwrap();
        stats.trades.iter().find(|t| t.direction == "Sell").cloned().expect("a sell happened")
    }

    #[test]
    fn b6_open_gap_fill_is_reserved_for_stop_loss_exits() {
        let req = us_request(&["AAA"], 10_000.0);
        let plan = stop_plan("1500");
        // Stop 95 gapped through: open 80, close 90 -> STOP_LOSS fills at the open.
        let stop = sell_trade(&gap_bars(90.0, 1000.0), &plan, &req);
        assert_eq!(stop.reason, "STOP_LOSS");
        assert_eq!(stop.price, 80.0);
        // Same opening gap but the bar recovers and exits through the ordinary rule: close fill.
        let ordinary = sell_trade(&gap_bars(100.0, 2000.0), &plan, &req);
        assert_ne!(ordinary.reason, "STOP_LOSS");
        assert_eq!(ordinary.price, 100.0);
    }


    // ---- BT #80 B1: fill_model next_bar_open / intraday_hl (N6) ----

    fn b1_plan(risk: &str) -> RuntimeGraphPlan {
        b1_plan_sized(risk, "")
    }

    fn b1_plan_sized(risk: &str, sizing: &str) -> RuntimeGraphPlan {
        let yaml = format!(
            "version: '1.2'\nmetadata: {{name: b1}}\nstrategy:\n  id: b1\n{sizing}  entry:\n    conditions:\n      - {{indicator: volume, operator: less_than, value: 1500}}\n  exit:\n    conditions:\n      - {{indicator: volume, operator: greater_than, value: 99999}}\nrisk: {risk}\n"
        );
        let doc = crate::parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) = crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), "1d", &Default::default(), "us").unwrap();
        plan.unwrap()
    }

    fn b1_trades(model: &str, candles: &[Candle], plan: &RuntimeGraphPlan) -> Vec<TradeInfo> {
        let mut req = us_request(&["AAA"], 10_000.0);
        req.fill_model = model.into();
        let (_, stats) = run_single_symbol("AAA", 10_000.0, candles, None, None, Some(plan), None, None, &req, CandleInterval::Daily).unwrap();
        stats.trades
    }

    fn ohlc(n: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
        Candle::new(day(n), o, h, l, c, 1000.0)
    }

    // ---- BT #80 O1: 전략 단위 지정가·스톱 주문 ----

    fn o1_plan(order: &str, risk: &str, timeframe: &str) -> RuntimeGraphPlan {
        let order = if order.is_empty() { String::new() } else { format!("  order: {order}\n") };
        let yaml = format!(
            "version: '1.2'\nmetadata: {{name: o1}}\nstrategy:\n  id: o1\n{order}  entry:\n    conditions:\n      - {{indicator: volume, operator: less_than, value: 1500}}\n  exit:\n    conditions:\n      - {{indicator: volume, operator: greater_than, value: 2000}}\nrisk: {risk}\n"
        );
        let doc = crate::parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) = crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), timeframe, &Default::default(), "us").unwrap();
        plan.unwrap()
    }

    fn o1_trades(candles: &[Candle], plan: &RuntimeGraphPlan, interval: &str, fill_model: &str) -> Vec<TradeInfo> {
        let mut req = us_request(&["AAA"], 10_000.0);
        req.fill_model = fill_model.into();
        if interval != "1d" {
            req.interval = interval.into();
            req.end_date = "2024-01-31".into();
        }
        let candle_interval = req.candle_interval().unwrap();
        let (_, stats) = run_single_symbol("AAA", 10_000.0, candles, None, None, Some(plan), None, None, &req, candle_interval).unwrap();
        stats.trades
    }

    fn ohlcv(n: i64, o: f64, h: f64, l: f64, c: f64, v: f64) -> Candle {
        Candle::new(day(n), o, h, l, c, v)
    }

    #[test]
    fn o1_limit_buy_fills_at_the_better_of_open_and_limit_and_only_when_touched() {
        let plan = o1_plan("{type: limit, offset_pct: -2}", "{}", "1d");
        // signal close 100 -> limit 98. Bar1 touches 98 from above: fills at the limit.
        let touched = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 99.0, 100.0, 97.0, 99.0, 3000.0)];
        let trades = o1_trades(&touched, &plan, "1d", "candle_close");
        assert_eq!((trades.len(), trades[0].price, trades[0].quantity), (1, 98.0, 102));
        // Gap-down open below the limit: price improvement, fills at the open.
        let gap = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 96.0, 99.0, 95.0, 97.0, 3000.0)];
        assert_eq!(o1_trades(&gap, &plan, "1d", "candle_close")[0].price, 96.0);
        // Never touched: no trade (BAR expires after one bar; the next signal re-prices from its own close).
        let missed = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 100.0, 101.0, 99.0, 100.0, 3000.0)];
        assert!(o1_trades(&missed, &plan, "1d", "candle_close").is_empty());
        // The pending limit is independent of the market fill model.
        assert_eq!(o1_trades(&touched, &plan, "1d", "next_bar_open")[0].price, 98.0);
    }

    #[test]
    fn o1_limit_sell_and_stop_buy_fill_with_gap_rules() {
        // Limit entry above the close fills at the open (improvement); the exit signal sells at +2%.
        let plan = o1_plan("{type: limit, offset_pct: 2}", "{}", "1d");
        let candles = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 101.0, 111.0, 100.0, 110.0, 3000.0),
            ohlcv(2, 111.0, 113.0, 110.0, 112.0, 3000.0),
        ];
        let trades = o1_trades(&candles, &plan, "1d", "candle_close");
        assert_eq!((trades[0].direction.as_str(), trades[0].price), ("Buy", 101.0));
        assert_eq!((trades[1].direction.as_str(), trades[1].price), ("Sell", 112.2), "sell limit 110*1.02, open below it");
        let gap_up = [candles[0], candles[1], ohlcv(2, 115.0, 116.0, 114.0, 115.0, 3000.0)];
        assert_eq!(o1_trades(&gap_up, &plan, "1d", "candle_close")[1].price, 115.0, "gap above the limit fills at the open");
        // Buy stop (breakout): triggers at high >= 102 and fills at max(open, trigger).
        let stop = o1_plan("{type: stop, offset_pct: 2}", "{}", "1d");
        let breakout = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 100.0, 103.0, 99.0, 102.0, 3000.0)];
        assert_eq!(o1_trades(&breakout, &stop, "1d", "candle_close")[0].price, 102.0);
        let gap_stop = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 104.0, 105.0, 103.0, 104.0, 3000.0)];
        assert_eq!(o1_trades(&gap_stop, &stop, "1d", "candle_close")[0].price, 104.0, "gap above the trigger fills at the open");
        let quiet = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 100.0, 101.0, 99.0, 100.0, 3000.0)];
        assert!(o1_trades(&quiet, &stop, "1d", "candle_close").is_empty());
    }

    #[test]
    fn o1_bar_tif_expires_after_one_bar_and_day_tif_carries_within_the_trading_day_only() {
        let at = |day_offset: i64, hour: u32, minute: u32| et(hour, minute) + day_offset * 86_400;
        let bar = |ts: i64, o: f64, h: f64, l: f64, c: f64, v: f64| Candle::new(ts, o, h, l, c, v);
        // Signal at 10:00 (close 100, limit 98). Bars at 10:05/10:10 stay above 98, 10:15 touches.
        // Volume 3000 after the signal bar keeps new entry signals (and thus re-pricing) off.
        let intraday = [
            bar(at(0, 10, 0), 100.0, 100.0, 100.0, 100.0, 1000.0),
            bar(at(0, 10, 5), 100.0, 101.0, 99.0, 100.0, 3000.0),
            bar(at(0, 10, 10), 100.0, 101.0, 99.0, 100.0, 3000.0),
            bar(at(0, 10, 15), 99.0, 99.0, 97.0, 98.0, 3000.0),
        ];
        let day_plan = o1_plan("{type: limit, offset_pct: -2, time_in_force: DAY}", "{}", "5m");
        let trades = o1_trades(&intraday, &day_plan, "5m", "candle_close");
        assert_eq!((trades.len(), trades[0].price), (1, 98.0), "DAY carries to the 3rd bar of the same day");
        let bar_plan = o1_plan("{type: limit, offset_pct: -2, time_in_force: BAR}", "{}", "5m");
        assert!(o1_trades(&intraday, &bar_plan, "5m", "candle_close").is_empty(), "BAR is gone after the next bar");
        // Next trading day: a DAY order from the previous day is expired even though the price touches.
        let overnight = [
            bar(at(0, 10, 0), 100.0, 100.0, 100.0, 100.0, 1000.0),
            bar(at(0, 10, 5), 100.0, 101.0, 99.0, 100.0, 3000.0),
            bar(at(1, 10, 0), 99.0, 99.0, 97.0, 98.0, 3000.0),
        ];
        assert!(o1_trades(&overnight, &day_plan, "5m", "candle_close").is_empty(), "day change expires a DAY order");
    }

    #[test]
    fn o1_market_or_omitted_order_runs_the_existing_path_unchanged() {
        let candles = [ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0), ohlcv(1, 99.0, 100.0, 97.0, 99.0, 3000.0), ohlcv(2, 99.0, 99.0, 98.0, 98.0, 3000.0)];
        let omitted = o1_plan("", "{}", "1d");
        let market = o1_plan("{type: market}", "{}", "1d");
        assert!(market.order.is_none());
        for model in ["candle_close", "next_bar_open", "intraday_hl"] {
            let (a, b) = (o1_trades(&candles, &omitted, "1d", model), o1_trades(&candles, &market, "1d", model));
            let key = |t: &[TradeInfo]| t.iter().map(|x| (x.direction.clone(), x.price, x.quantity, x.reason.clone())).collect::<Vec<_>>();
            assert_eq!(key(&a), key(&b), "{model}");
            assert!(!a.is_empty(), "{model}");
        }
    }

    #[test]
    fn o1_offset_ticks_snap_to_the_tick_grid_against_the_order() {
        use crate::graph_runtime::model::{OrderOffset, StrategyOrderKind, StrategyOrderRule};
        let rule = |kind, offset| StrategyOrderRule { kind, offset, day: false };
        // US: 0.01 at or above $1, 0.0001 below.
        let us = |p: f64| Ok(if p >= 1.0 { 0.01 } else { 0.0001 });
        let t = strategy_order_target(&rule(StrategyOrderKind::Limit, OrderOffset::Ticks(-3)), 50.0, true, &us).unwrap().unwrap();
        assert!((t - 49.97).abs() < 1e-9, "{t}");
        // KRX style band: 100 won ticks from 50,000 to 200,000.
        let krx = |p: f64| Ok(if p < 2_000.0 { 1.0 } else if p < 5_000.0 { 5.0 } else if p < 20_000.0 { 10.0 } else if p < 50_000.0 { 50.0 } else if p < 200_000.0 { 100.0 } else { 500.0 });
        let t = strategy_order_target(&rule(StrategyOrderKind::Limit, OrderOffset::Ticks(2)), 70_000.0, false, &krx).unwrap().unwrap();
        assert_eq!(t, 70_200.0);
        // Percent offsets snap against the order: limit buy and stop sell down, limit sell and stop buy up.
        let pct = |kind, buy| strategy_order_target(&rule(kind, OrderOffset::Pct(-0.5)), 70_000.0, buy, &krx).unwrap().unwrap();
        assert_eq!(pct(StrategyOrderKind::Limit, true), 69_600.0, "69,650 -> down");
        assert_eq!(pct(StrategyOrderKind::Limit, false), 69_700.0, "69,650 -> up");
        assert_eq!(pct(StrategyOrderKind::Stop, true), 69_700.0);
        assert_eq!(pct(StrategyOrderKind::Stop, false), 69_600.0);
        // The tick offset crosses a band: the tick of the signal close sets the step, the grid of the target snaps it.
        let across = strategy_order_target(&rule(StrategyOrderKind::Limit, OrderOffset::Ticks(1)), 49_950.0, false, &krx).unwrap().unwrap();
        assert_eq!(across, 50_000.0);
    }

    #[test]
    fn o1_protective_exit_is_not_delayed_by_the_entry_order_type() {
        let risk = "{stop_loss: {enabled: true, percent: 5}}";
        let plan = o1_plan("{type: limit, offset_pct: -2}", risk, "1d");
        // Limit entry at 98 on bar1; bar2 closes at 90 (-8%): the stop-loss sells at that bar's close at once.
        let candles = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 99.0, 100.0, 97.0, 99.0, 3000.0),
            ohlcv(2, 95.0, 95.0, 89.0, 90.0, 3000.0),
        ];
        let trades = o1_trades(&candles, &plan, "1d", "candle_close");
        assert_eq!(trades.len(), 2, "{trades:?}");
        assert_eq!((trades[1].direction.as_str(), trades[1].reason.as_str(), trades[1].price), ("Sell", "STOP_LOSS", 90.0));
        // An exit signal while an entry order is still pending cancels it.
        let at = |minute: u32| et(10, minute);
        let bar = |ts: i64, o: f64, h: f64, l: f64, v: f64| Candle::new(ts, o, h, l, o, v);
        let day_plan = o1_plan("{type: limit, offset_pct: -2, time_in_force: DAY}", "{}", "5m");
        let kept = [bar(at(0), 100.0, 100.0, 100.0, 1000.0), bar(at(5), 100.0, 101.0, 99.0, 1700.0), bar(at(10), 99.0, 99.0, 97.0, 1700.0)];
        assert_eq!(o1_trades(&kept, &day_plan, "5m", "candle_close").len(), 1, "no opposite signal: the DAY limit stays and fills at 10:10");
        // A pending exit limit (101) does not hold the protective exit back: the stop-loss sells at the close at once.
        let pending_sell = o1_plan("{type: limit, offset_pct: 1, time_in_force: DAY}", risk, "5m");
        let held = [bar(at(0), 100.0, 100.0, 100.0, 1000.0), bar(at(5), 100.0, 100.0, 99.5, 3000.0), bar(at(10), 92.0, 93.0, 90.0, 1700.0)];
        let trades = o1_trades(&held, &pending_sell, "5m", "candle_close");
        assert_eq!(trades.len(), 2, "{trades:?}");
        assert_eq!((trades[1].reason.as_str(), trades[1].price), ("STOP_LOSS", 92.0));
    }

    #[test]
    fn o1_intraday_hl_does_not_time_travel_exit_at_open_after_midbar_limit_or_stop_entry() {
        // Breakout stop buy at 102 on open=100, high=103, low=99, close=102 with 1% stop loss (100.98):
        // candle.open=100 happened BEFORE the breakout buy at 102 and must NOT trigger a STOP_LOSS at 100.
        let stop_plan = o1_plan("{type: stop, offset_pct: 2}", "{stop_loss: {enabled: true, percent: 1}}", "1d");
        let stop_candles = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 100.0, 103.0, 99.0, 102.0, 3000.0),
        ];
        let stop_trades = o1_trades(&stop_candles, &stop_plan, "1d", "intraday_hl");
        assert_eq!(stop_trades.len(), 1, "no time-travel stop at past open: {stop_trades:?}");
        assert_eq!((stop_trades[0].direction.as_str(), stop_trades[0].price), ("Buy", 102.0));

        // Limit buy at 98 on open=100, high=101, low=98, close=98.5 with 1% take profit (98.98):
        // candle.open=100 happened BEFORE the limit buy at 98 and must NOT trigger a TAKE_PROFIT at 100.
        let limit_plan = o1_plan("{type: limit, offset_pct: -2}", "{take_profit: {enabled: true, percent: 1}}", "1d");
        let limit_candles = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 100.0, 101.0, 98.0, 98.5, 3000.0),
        ];
        let limit_trades = o1_trades(&limit_candles, &limit_plan, "1d", "intraday_hl");
        assert_eq!(limit_trades.len(), 1, "no time-travel take-profit at past open: {limit_trades:?}");
        assert_eq!((limit_trades[0].direction.as_str(), limit_trades[0].price), ("Buy", 98.0));
    }

    #[test]
    fn o1_day_tif_on_daily_bars_acts_like_bar() {
        // WTS-compatible `limit + DAY` on daily bars must fill on the next daily bar when touched,
        // and expire after 1 bar if untouched (never instantaneously dropped due to day change).
        let plan = o1_plan("{type: limit, offset_pct: -2, time_in_force: DAY}", "{}", "1d");
        let touched = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 99.0, 100.0, 97.0, 99.0, 3000.0),
        ];
        let trades = o1_trades(&touched, &plan, "1d", "candle_close");
        assert_eq!(trades.len(), 1, "daily DAY limit must fill on bar 1: {trades:?}");
        assert_eq!((trades[0].direction.as_str(), trades[0].price), ("Buy", 98.0));

        // Missed on bar 1, touched only on bar 2: expired after 1 bar (same as BAR on daily).
        let missed_then_touched = [
            ohlcv(0, 100.0, 100.0, 100.0, 100.0, 1000.0),
            ohlcv(1, 100.0, 101.0, 99.0, 100.0, 3000.0),
            ohlcv(2, 99.0, 99.0, 97.0, 98.0, 3000.0),
        ];
        assert!(o1_trades(&missed_then_touched, &plan, "1d", "candle_close").is_empty());
    }

    #[test]
    fn o1_intraday_hl_protective_stop_beats_pending_limit_sell_and_cancels_scale_in() {
        // Scenario A: holding at 100 with 5% stop (95) and a pending limit sell at 101.
        // Next bar gaps down to 90 (below stop 95) while high touches 102: STOP_LOSS at 90 MUST win.
        let plan = o1_plan(
            "{type: limit, offset_pct: 1, time_in_force: DAY}",
            "{stop_loss: {enabled: true, percent: 5}}",
            "5m",
        );
        let at = |minute: u32| et(10, minute);
        let bar = |ts: i64, o: f64, h: f64, l: f64, c: f64, v: f64| Candle::new(ts, o, h, l, c, v);
        // Bar 0: entry signal (limit buy 101). Bar 1: fills at open 100 (improvement), and triggers general sell (volume 3000 -> limit sell 101).
        // Bar 2: gaps down to 90, low 88, high 102 -> STOP_LOSS must fill at 90, NOT limit sell at 101.
        let candles = [
            bar(at(0), 100.0, 100.0, 100.0, 100.0, 1000.0),
            bar(at(5), 100.0, 100.0, 100.0, 100.0, 3000.0),
            bar(at(10), 90.0, 102.0, 88.0, 95.0, 1700.0),
        ];
        let trades = o1_trades(&candles, &plan, "5m", "intraday_hl");
        assert_eq!(trades.len(), 2, "{trades:?}");
        assert_eq!((trades[1].direction.as_str(), trades[1].reason.as_str(), trades[1].price), ("Sell", "STOP_LOSS", 90.0));

        // Scenario B: pending DAY scale_in buy (adjustment=true) must be cancelled when intraday_exit
        // stops out the position, and must NEVER resurrect as a fresh entry on a later bar.
        let scale_yaml = "\
version: '1.2'
metadata: {name: o1_scale_cancel}
strategy:
  id: o1_scale_cancel
  order: {type: limit, offset_pct: -10, time_in_force: DAY}
  position_sizing: {basis: equity_pct, value: 50}
  entry:
    conditions:
      - {indicator: volume, operator: less_than, value: 1200}
  trading:
    conditions:
      - {indicator: volume, operator: between, compare_low: 1300, compare_high: 1600, action: scale_in, sizing_basis: equity_pct, sizing_value: 25}
  exit:
    conditions:
      - {indicator: volume, operator: greater_than, value: 99999}
risk:
  stop_loss: {enabled: true, percent: 5}
";
        let doc = crate::parser::parse_yaml_str(scale_yaml).unwrap();
        let (_, _, scale_plan) = crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), "5m", &Default::default(), "us").unwrap();
        let scale_plan = scale_plan.unwrap();
        // Bar 0 (v=1000): entry signal -> limit buy 90 (100 * 0.90).
        // Bar 1 (o=90, v=1500): fills entry at 90, and trading scale_in signal -> pending DAY scale_in limit at 81 (90 * 0.90).
        // Bar 2 (o=89, l=84, c=86, v=2000): intraday_exit STOP_LOSS at 85.5 (90*0.95) closes position; pending scale_in at 81 is NOT touched and must be cancelled.
        // Bar 3 (o=85, l=80, c=82, v=2000): touches 81 -> MUST NOT fill as zombie fresh entry!
        let scale_candles = [
            bar(at(0), 100.0, 100.0, 100.0, 100.0, 1000.0),
            bar(at(5), 90.0, 91.0, 90.0, 90.0, 1500.0),
            bar(at(10), 89.0, 89.0, 84.0, 86.0, 2000.0),
            bar(at(15), 85.0, 85.0, 80.0, 82.0, 2000.0),
        ];
        let scale_trades = o1_trades(&scale_candles, &scale_plan, "5m", "intraday_hl");
        assert_eq!(scale_trades.len(), 2, "zombie scale_in must not fire after stop-out: {scale_trades:?}");
        assert_eq!((scale_trades[0].direction.as_str(), scale_trades[1].reason.as_str()), ("Buy", "STOP_LOSS"));
    }

    const B1_RISK: &str = "{stop_loss: {enabled: true, percent: 5}, take_profit: {enabled: true, percent: 10}}";

    #[test]
    fn b1_default_fill_model_is_candle_close_and_empty_string_matches() {
        let plan = b1_plan(B1_RISK);
        let candles = vec![ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 105.0, 112.0, 104.0, 111.0), ohlc(2, 111.0, 111.0, 111.0, 111.0)];
        let a = b1_trades("candle_close", &candles, &plan);
        let b = b1_trades("", &candles, &plan);
        assert_eq!(a.len(), b.len());
        assert_eq!(a[0].price, 100.0, "candle_close buys at the signal bar close");
        for (x, y) in a.iter().zip(&b) {
            assert_eq!((x.price, x.quantity, &x.reason), (y.price, y.quantity, &y.reason));
        }
    }

    #[test]
    fn b1_candle_close_take_profit_never_uses_the_open_gap_price() {
        let plan = b1_plan(B1_RISK);
        // Opens at 120 (above TP 110) and closes at 112: ordinary exits fill at the close.
        let candles = vec![ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 120.0, 120.0, 111.0, 112.0)];
        let trades = b1_trades("candle_close", &candles, &plan);
        let sell = trades.iter().find(|t| t.direction == "Sell").expect("take profit");
        assert_eq!(sell.price, 112.0);
    }

    #[test]
    fn b1_next_bar_open_fills_the_next_bar_open_and_drops_the_last_bar_signal() {
        let plan = b1_plan("{}");
        let candles = vec![ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 105.0, 110.0, 104.0, 108.0), ohlc(2, 108.0, 109.0, 107.0, 108.0)];
        let trades = b1_trades("next_bar_open", &candles, &plan);
        assert_eq!(trades.len(), 1);
        assert_eq!((trades[0].direction.as_str(), trades[0].price), ("Buy", 105.0));
        assert_eq!(trades[0].time, trade_time_string_for_market(day(1), CandleInterval::Daily, true));
        // A signal on the only/last bar has no next bar to fill on.
        let last = b1_trades("next_bar_open", &candles[..1], &plan);
        assert!(last.is_empty(), "{last:?}");
    }

    #[test]
    fn b1_intraday_hl_rule1_entry_bar_low_and_high_trigger_immediately() {
        let plan = b1_plan(B1_RISK);
        // Entry at bar-1 open 100; the same bar's low 94 reaches the stop 95.
        let stop = b1_trades("intraday_hl", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 100.0, 101.0, 94.0, 98.0)], &plan);
        assert_eq!((stop[0].direction.as_str(), stop[0].price), ("Buy", 100.0));
        assert_eq!((stop[1].direction.as_str(), stop[1].reason.as_str(), stop[1].price), ("Sell", "STOP_LOSS", 95.0));
        assert_eq!(stop[0].time, stop[1].time);
        // The same bar's high 111 reaches the target 110.
        let tp = b1_trades("intraday_hl", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 100.0, 111.0, 99.0, 105.0)], &plan);
        assert_eq!((tp[1].reason.as_str(), tp[1].price), ("TAKE_PROFIT", 110.0));
    }

    #[test]
    fn b1_intraday_hl_rule2_stop_wins_when_both_levels_touch() {
        let plan = b1_plan(B1_RISK);
        let trades = b1_trades("intraday_hl", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 100.0, 112.0, 94.0, 100.0)], &plan);
        assert_eq!((trades[1].reason.as_str(), trades[1].price), ("STOP_LOSS", 95.0));
    }

    #[test]
    fn b1_intraday_hl_rule3_gap_fills_at_the_open_not_the_untouched_level() {
        let plan = b1_plan(B1_RISK);
        let held = |day2: Candle| vec![ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 100.0, 100.0, 100.0, 100.0), day2];
        let down = b1_trades("intraday_hl", &held(ohlc(2, 90.0, 92.0, 88.0, 91.0)), &plan);
        assert_eq!((down[1].reason.as_str(), down[1].price), ("STOP_LOSS", 90.0));
        let up = b1_trades("intraday_hl", &held(ohlc(2, 115.0, 118.0, 114.0, 116.0)), &plan);
        assert_eq!((up[1].reason.as_str(), up[1].price), ("TAKE_PROFIT", 115.0));
        // Held position, level touched inside the bar: exactly the level.
        let inside = b1_trades("intraday_hl", &held(ohlc(2, 99.0, 100.0, 94.0, 97.0)), &plan);
        assert_eq!((inside[1].reason.as_str(), inside[1].price), ("STOP_LOSS", 95.0));
    }

    #[test]
    fn b1_intraday_hl_uses_atr_stop_and_r_multiple_target() {
        let plan = b1_plan("{stop_loss: {enabled: true, basis: atr, atr_period: 2, atr_multiplier: 1}, take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}}");
        let flat = |n: i64, volume: f64| Candle::new(day(n), 100.0, 102.0, 98.0, 100.0, volume);
        let mut candles: Vec<Candle> = (0..6).map(|n| flat(n, 2000.0)).collect();
        candles.push(flat(6, 1000.0));
        let with_last = |last: Candle| {
            let mut v = candles.clone();
            v.push(last);
            v
        };
        // ATR 4 → stop 96, 1R = 4 → target 108.
        let stop = b1_trades("intraday_hl", &with_last(Candle::new(day(7), 100.0, 101.0, 95.0, 99.0, 2000.0)), &plan);
        assert_eq!((stop[1].reason.as_str(), stop[1].price), ("STOP_LOSS", 96.0), "{stop:?}");
        let tp = b1_trades("intraday_hl", &with_last(Candle::new(day(7), 100.0, 109.0, 99.0, 105.0, 2000.0)), &plan);
        assert_eq!((tp[1].reason.as_str(), tp[1].price), ("TAKE_PROFIT", 108.0), "{tp:?}");
    }


    #[test]
    fn b1_intraday_hl_equity_pct_stop_works_on_the_entry_bar() {
        // 총자산 10_000 의 1% = 100 손실에서 청산. 진입가 100 · 수량 100 → 주당 1 하락 = 99.
        let plan = b1_plan("{stop_loss: {enabled: true, basis: equity_pct, percent: 1}}");
        let trades = b1_trades("intraday_hl", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 100.0, 100.0, 98.0, 99.5)], &plan);
        assert_eq!((trades[1].reason.as_str(), trades[1].price), ("STOP_LOSS", 99.0), "{trades:?}");
        assert_eq!(trades[0].time, trades[1].time);
    }

    #[test]
    fn b1_candle_close_equity_pct_gap_reference_uses_the_loss_budget_not_entry_pct() {
        // Half-size position (50 shares): 5% of equity = 500 → 10 per share → stop 90 (entry-pct would say 95).
        let plan = b1_plan_sized("{stop_loss: {enabled: true, basis: equity_pct, percent: 5}}", "  position_sizing:\n    basis: equity_pct\n    value: 50\n");
        // Open 92 is above the real stop 90 (but below 95), so the exit fills at the close (89), not the open.
        let trades = b1_trades("candle_close", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 92.0, 92.0, 88.0, 89.0)], &plan);
        assert_eq!(trades[0].quantity, 50);
        let sell = trades.iter().find(|t| t.direction == "Sell").expect("stop");
        assert_eq!((sell.reason.as_str(), sell.price), ("STOP_LOSS", 89.0), "{trades:?}");
        // Open 88 gapped through 90: fills at the open.
        let gap = b1_trades("candle_close", &[ohlc(0, 100.0, 100.0, 100.0, 100.0), ohlc(1, 88.0, 92.0, 86.0, 89.0)], &plan);
        assert_eq!(gap.iter().find(|t| t.direction == "Sell").unwrap().price, 88.0);
    }

    #[test]
    fn b6_terminal_liquidation_has_its_own_reason_and_fills_at_the_close() {
        let mut req = us_request(&["AAA"], 10_000.0);
        req.membership_evidence = vec![crate::master::PointInTimeMembershipEvidence {
            symbol: "AAA".into(), status: "verified".into(), reason: String::new(), generation: None,
            requested_start: "2024-01-02".into(), requested_end: "2024-01-31".into(), source: None,
            first_observed_date: None, last_observed_date: Some("2024-01-03".into()),
            terminal_position_policy: Some("liquidate_at_last_observed_close".into()),
        }];
        let plan = stop_plan("99999");
        let terminal = sell_trade(&gap_bars(100.0, 1000.0), &plan, &req);
        assert_eq!(terminal.reason, "TERMINAL_LIQUIDATION");
        assert_eq!(terminal.price, 100.0);
    }

    fn et(hour: u32, minute: u32) -> i64 {
        use chrono::TimeZone;
        chrono_tz::America::New_York.with_ymd_and_hms(2024, 1, 8, hour, minute, 0).single().unwrap().timestamp()
    }

    fn four_session_bars() -> Vec<Candle> {
        // premarket, regular, after and (Monday evening) daytime bar starts.
        [et(4, 0), et(10, 0), et(16, 30), et(20, 0)]
            .into_iter().map(|ts| Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 1e6)).collect()
    }

    fn us_minute_request(window: Option<&str>) -> RunRequest {
        RunRequest {
            market: "us".into(), interval: "5m".into(), session: window.map(str::to_string),
            symbols: vec!["AAA".into()], start_date: "2024-01-08".into(), end_date: "2024-01-09".into(),
            initial_capital: 10_000.0, ..Default::default()
        }
    }

    #[test]
    fn book_snapshots_resolve_by_offset_key_with_a_naive_fallback_outside_the_dst_fold() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let snapshot = |price: f64| super::super::HistoricalBookSnapshot {
            asks: vec![super::super::HistoricalBookLevel { price, quantity: 1 }], ..Default::default()
        };
        // 11월 폴백 날(ET 01:30 이 두 번) + 평범한 날 + KR(옛 키는 UTC 벽시계).
        let fold_edt = at("2026-11-01T05:30:00Z");
        let fold_est = at("2026-11-01T06:30:00Z");
        let plain = at("2026-03-04T15:00:00Z"); // 10:00 EST
        let candles = vec![
            Candle::new(fold_edt, 1.0, 1.0, 1.0, 1.0, 1e6),
            Candle::new(fold_est, 1.0, 1.0, 1.0, 1.0, 1e6),
            Candle::new(plain, 1.0, 1.0, 1.0, 1.0, 1e6),
        ];
        let mut req = us_minute_request(None);
        req.book_snapshots.insert("AAA".into(), BTreeMap::from([
            ("2026-11-01T01:30:00-04:00".to_string(), snapshot(10.0)),
            ("2026-11-01T01:30:00-05:00".to_string(), snapshot(20.0)),
            ("2026-03-04T10:00:00".to_string(), snapshot(30.0)), // 오프셋 없는 옛 키
        ]));
        let interval = CandleInterval::Minute(5);
        let sim = SymbolSim::new("AAA", &candles, None, None, None, None, None, &req, interval);
        let ask = |ts: i64| sim.book_at(ts).map(|b| b.asks[0].price);
        assert_eq!(ask(fold_edt), Some(10.0));
        assert_eq!(ask(fold_est), Some(20.0), "폴백 두 시각은 오프셋으로 구분된다");
        assert_eq!(ask(plain), Some(30.0), "모호하지 않은 구간은 옛 naive 키로도 찾는다");
        // 모호 구간의 naive 키는 어느 쪽에도 붙지 않는다.
        req.book_snapshots.insert("AAA".into(), BTreeMap::from([("2026-11-01T01:30:00".to_string(), snapshot(99.0))]));
        let sim = SymbolSim::new("AAA", &candles, None, None, None, None, None, &req, interval);
        assert!(sim.book_at(fold_edt).is_none() && sim.book_at(fold_est).is_none());
        // KR 옛 키는 UTC 벽시계, 새 키는 +09:00.
        let mut kr = RunRequest { interval: "5m".into(), symbols: vec!["AAA".into()], ..Default::default() };
        let kr_ts = at("2026-03-04T00:05:00Z");
        kr.book_snapshots.insert("AAA".into(), BTreeMap::from([("2026-03-04T09:05:00+09:00".to_string(), snapshot(1.0))]));
        let kr_candles = vec![Candle::new(kr_ts, 1.0, 1.0, 1.0, 1.0, 1e6)];
        let sim = SymbolSim::new("AAA", &kr_candles, None, None, None, None, None, &kr, interval);
        assert_eq!(sim.book_at(kr_ts).map(|b| b.asks[0].price), Some(1.0));
        kr.book_snapshots.insert("AAA".into(), BTreeMap::from([("2026-03-04T00:05:00".to_string(), snapshot(2.0))]));
        let sim = SymbolSim::new("AAA", &kr_candles, None, None, None, None, None, &kr, interval);
        assert_eq!(sim.book_at(kr_ts).map(|b| b.asks[0].price), Some(2.0));
    }

    #[test]
    fn bt106_entries_are_gated_to_the_selected_us_order_window_while_all_sessions_feed_the_run() {
        let candles = four_session_bars();
        let buy = condition("close > 0");
        for (window, entry_bar) in [("premarket", 0), ("regular", 1), ("after", 2), ("daytime", 3)] {
            let req = us_minute_request(Some(window));
            let interval = req.candle_interval().unwrap();
            let (curve, stats) = run_single_symbol("AAA", 10_000.0, &candles, Some(&buy), None, None, None, None, &req, interval).unwrap();
            assert_eq!(curve.len(), 4, "{window}: every session bar is still processed");
            let ordered: Vec<usize> = stats.trace.iter()
                .filter(|row| !row["order"].is_null()).map(|row| row["bar"].as_u64().unwrap() as usize).collect();
            assert_eq!(ordered, vec![entry_bar], "{window}");
        }
        // No window selected: the first bar is the entry, as before.
        let req = us_minute_request(None);
        let interval = req.candle_interval().unwrap();
        let (_, stats) = run_single_symbol("AAA", 10_000.0, &candles, Some(&buy), None, None, None, None, &req, interval).unwrap();
        assert_eq!(stats.trace.iter().position(|row| !row["order"].is_null()), Some(0));
    }

    #[test]
    fn bt106_rebalance_buy_is_blocked_outside_the_selected_order_window() {
        let candles = four_session_bars();
        let buy = condition("close > 0");
        let added = |window: Option<&str>| -> i64 {
            let req = us_minute_request(window);
            let interval = req.candle_interval().unwrap();
            let mut sim = SymbolSim::new("AAA", &candles[1..3], Some(&buy), None, None, None, None, &req, interval);
            let mut cash = 10_000.0;
            let shared = Some(SharedContext { others_value: 0.0, symbol_count: 2 });
            // Window-open bar: half the equity goes in; then the after-hours bar passes.
            sim.step(0, &mut cash, shared).unwrap();
            let held = sim.position_qty;
            sim.step(1, &mut cash, shared).unwrap();
            let target_units = 10_000_i128 * 10_000;
            sim.rebalance_buy(candles[2].ts, target_units, &mut cash, 10_000.0).unwrap();
            sim.position_qty - held
        };
        assert_eq!(added(Some("regular")), 0, "after-hours bar is outside the regular window");
        assert!(added(None) > 0, "control: without a window the rebalance tops up");
    }
}

/// BT #81 R3: 공유 현금 원장의 포트폴리오 위험 규칙(고정자료 단언은 `portfolio_risk.rs`, 여기는 원장에 실제로 배선됐는지).
#[cfg(test)]
mod r3_ledger_tests {
    use super::*;
    use std::collections::HashMap;

    fn day(n: i64) -> i64 {
        chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() + n * 86_400
    }

    fn us_req(symbols: &[&str], capital: f64, model: &str) -> RunRequest {
        RunRequest {
            market: "us".into(),
            interval: "1d".into(),
            symbols: symbols.iter().map(|s| s.to_string()).collect(),
            start_date: "2024-01-02".into(),
            end_date: "2024-01-31".into(),
            initial_capital: capital,
            fill_model: model.into(),
            ..Default::default()
        }
    }

    fn flat(prices: &[f64]) -> Vec<Candle> {
        prices.iter().enumerate().map(|(i, p)| Candle::new(day(i as i64), *p, *p, *p, *p, 1e6)).collect()
    }

    fn plan(sizing: &str, risk: &str, entry: f64, exit: f64) -> RuntimeGraphPlan {
        let yaml = format!(
            "version: '1.2'\nmetadata: {{name: r3}}\nstrategy:\n  id: r3\n{sizing}  entry:\n    conditions:\n      - {{indicator: close, operator: greater_than, value: {entry}}}\n  exit:\n    conditions:\n      - {{indicator: close, operator: less_than, value: {exit}}}\nrisk: {risk}\n"
        );
        let doc = crate::parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) =
            crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), "1d", &Default::default(), "us").unwrap();
        plan.unwrap()
    }

    fn with_books(req: &mut RunRequest, data: &[(&str, Vec<Candle>)]) {
        if req.fill_model != "order_book" {
            return;
        }
        for (symbol, candles) in data {
            let rows = candles
                .iter()
                .map(|c| {
                    let level = vec![super::super::HistoricalBookLevel { price: c.close, quantity: 1_000_000 }];
                    let key = candle_time_key_for_market(c.ts, CandleInterval::Daily, true);
                    (key, super::super::HistoricalBookSnapshot { asks: level.clone(), bids: level, ..Default::default() })
                })
                .collect();
            req.book_snapshots.insert(symbol.to_string(), rows);
        }
    }

    fn ledger(req: &RunRequest, data: Vec<(&str, Vec<Candle>)>, plan: &RuntimeGraphPlan, every: Option<usize>) -> LedgerOutcome {
        let map: HashMap<String, Vec<Candle>> = data.into_iter().map(|(s, c)| (s.to_string(), c)).collect();
        let contexts = vec![None; req.symbols.len()];
        run_portfolio_ledger(req, &map, None, None, Some(plan), &contexts, None, CandleInterval::Daily, every).unwrap()
    }

    /// 4종 체결 모델 전부에서: 결정적 2패스(같은 봉에서 매도로 비운 슬롯을 앞 순서 종목이 바로 쓴다),
    /// `max_open_positions`(미보유 신규 종목만, 같은 봉 신규 진입 합산), `min_cash_reserve_pct`(유보선 침범 금지).
    #[test]
    fn two_pass_slots_and_cash_reserve_hold_under_every_fill_model() {
        let risk_plan = plan("", "{max_open_positions: 2, min_cash_reserve_pct: 10}", 50.0, 5.0);
        for model in ["candle_close", "next_bar_open", "intraday_hl", "order_book"] {
            // 종목 순서: AAA, CCC(3번째 봉에 신호), BBB(3번째 봉에 청산), DDD(처음부터 신호지만 슬롯이 없다).
            let data = vec![
                ("AAA", flat(&[100.0; 6])),
                ("CCC", flat(&[10.0, 10.0, 10.0, 100.0, 100.0, 100.0])),
                ("BBB", flat(&[100.0, 100.0, 100.0, 1.0, 1.0, 1.0])),
                ("DDD", flat(&[100.0; 6])),
            ];
            let mut req = us_req(&["AAA", "CCC", "BBB", "DDD"], 10_000.0, model);
            with_books(&mut req, &data);
            let out = ledger(&req, data, &risk_plan, None);
            let held: Vec<i64> = out.audit.holdings.iter().map(|h| h.0).collect();
            // AAA 50(슬롯당 총자산/2), BBB 는 유보선(10%) 때문에 40주까지만, 3번째 봉에 BBB 청산 → CCC 가 같은 봉에 4주(유보선 604 위).
            assert_eq!(held, vec![50, 4, 0, 0], "{model}");
            assert_eq!(out.audit.residual(), 0, "{model}");
            let summary = out.risk.expect("risk rules are on");
            assert!(summary.max_open_positions_blocks >= 1, "{model}: DDD never gets a slot: {summary:?}");
            assert!(summary.min_cash_reserve_caps >= 2, "{model}: {summary:?}");
            assert!(out.stats[3].trades.is_empty(), "{model}: DDD stays out");
            // 마지막 현금은 총자산의 유보선 아래로 내려가지 않는다.
            let cash = out.audit.final_cash_units as f64 / 10_000.0;
            assert!(cash >= 604.0 && cash <= 700.0, "{model}: cash {cash}");
        }
    }

    /// 보유 중인 종목의 추가 매수는 동시 보유 한도가 가득 차도 허용하고, 미보유 종목의 신규 진입은 막는다.
    #[test]
    fn scale_in_is_allowed_when_full_but_a_new_symbol_is_blocked() {
        let risk_plan = plan("  position_sizing: {basis: fixed_qty, value: 5}\n", "{max_open_positions: 2}", 0.0, 1.0);
        let candles = flat(&[100.0, 100.0]);
        let req = us_req(&["AAA"], 10_000.0, "candle_close");
        let full = Some(BuyGate { entries_blocked: false, open_positions: 2, reserve_cash: 0.0 });
        let intent = |adjustment: bool| OrderIntent {
            action: Action::Buy,
            reason: "T".into(),
            size: GraphOrderSize::Quantity(3),
            adjustment,
            post_fill: BTreeMap::new(),
            full_risk_exit: false,
            skip_bull_sell: false,
            bull: None,
            fill_price: None,
            no_slippage: false,
        };
        let mut sim = SymbolSim::new("AAA", &candles, None, None, Some(&risk_plan), None, None, &req, CandleInterval::Daily);
        let mut cash = 10_000.0;
        sim.step(0, &mut cash, None).unwrap();
        assert_eq!(sim.position_qty, 5);
        sim.set_buy_gate(full);
        let mut bar = sim.bar.take().unwrap();
        sim.place_order(&mut bar, &mut intent(true), 100.0, 100.0, None, &candles, &mut cash, 0.0, None).unwrap();
        assert_eq!(sim.position_qty, 8, "scale_in goes through while the book is full");
        // 같은 게이트에서 미보유 종목의 신규 진입은 막힌다.
        let mut fresh = SymbolSim::new("BBB", &candles, None, None, Some(&risk_plan), None, None, &req, CandleInterval::Daily);
        let mut cash = 10_000.0;
        fresh.prepare_bar(0).unwrap();
        fresh.set_buy_gate(full);
        let mut bar = fresh.bar.take().unwrap();
        fresh.place_order(&mut bar, &mut intent(false), 100.0, 100.0, None, &candles, &mut cash, 0.0, None).unwrap();
        assert_eq!(fresh.position_qty, 0);
        assert_eq!(fresh.stats.risk.max_open_positions, 1);
    }

    fn et_on(day_of_month: u32, hour: u32, minute: u32) -> i64 {
        use chrono::TimeZone;
        chrono_tz::America::New_York.with_ymd_and_hms(2024, 1, day_of_month, hour, minute, 0).single().unwrap().timestamp()
    }

    /// 일일 손실 한도: 발동 중에는 신규 매수만 막고 청산은 허용하며, 다음 거래일 첫 평가에서 풀린다.
    #[test]
    fn daily_loss_limit_blocks_new_buys_but_not_exits_and_releases_next_trading_day() {
        let risk_plan = plan("", "{daily_loss_limit_pct: 2}", 50.0, 85.0);
        let minute = |rows: &[(u32, u32, u32, f64)]| -> Vec<Candle> {
            rows.iter().map(|(d, h, m, p)| Candle::new(et_on(*d, *h, *m), *p, *p, *p, *p, 1e6)).collect()
        };
        let aaa = minute(&[(8, 10, 0, 100.0), (8, 10, 5, 90.0), (8, 10, 10, 90.0), (8, 10, 15, 80.0), (9, 10, 0, 40.0)]);
        let bbb = minute(&[(8, 10, 0, 10.0), (8, 10, 5, 10.0), (8, 10, 10, 100.0), (8, 10, 15, 100.0), (9, 10, 0, 100.0)]);
        let req = RunRequest {
            market: "us".into(), interval: "5m".into(), symbols: vec!["AAA".into(), "BBB".into()],
            start_date: "2024-01-08".into(), end_date: "2024-01-09".into(), initial_capital: 10_000.0, ..Default::default()
        };
        let map: HashMap<String, Vec<Candle>> = [("AAA".to_string(), aaa), ("BBB".to_string(), bbb)].into();
        let out = run_portfolio_ledger(&req, &map, None, None, Some(&risk_plan), &[None, None], None, CandleInterval::Minute(5), None).unwrap();
        // AAA 50주 → 5% 손실로 발동. 10:15 의 AAA 청산(매도)은 발동 중에도 나간다.
        assert!(out.stats[0].trades.iter().any(|t| t.direction == "Sell" && t.time.contains("2024-01-08")), "{:?}", out.stats[0].trades);
        // BBB 의 10:10·10:15 신호는 발동 중이라 막히고, 다음 거래일 첫 봉에서만 산다.
        let buys: Vec<_> = out.stats[1].trades.iter().filter(|t| t.direction == "Buy").collect();
        assert_eq!(buys.len(), 1, "{:?}", out.stats[1].trades);
        assert!(buys[0].time.contains("2024-01-09"), "{}", buys[0].time);
        let summary = out.risk.unwrap();
        assert_eq!(summary.daily_loss_triggers, 1);
        assert!(summary.circuit_breaker_blocked_entries >= 2, "{summary:?}");
        assert_eq!(out.audit.residual(), 0);
    }

    /// 누적 낙폭 한도: 매 봉 동적으로 판정해 낙폭이 한도 밑으로 회복되면 신규 진입을 다시 허용한다.
    #[test]
    fn drawdown_limit_blocks_then_releases_when_the_drawdown_recovers() {
        let risk_plan = plan("", "{max_drawdown_limit_pct: 10}", 50.0, 1.0);
        let data = vec![
            ("AAA", flat(&[100.0, 75.0, 75.0, 95.0, 95.0])),
            ("BBB", flat(&[10.0, 10.0, 60.0, 60.0, 60.0])),
        ];
        let req = us_req(&["AAA", "BBB"], 10_000.0, "candle_close");
        let out = ledger(&req, data, &risk_plan, None);
        let buys: Vec<_> = out.stats[1].trades.iter().filter(|t| t.direction == "Buy").collect();
        assert_eq!(buys.len(), 1, "{:?}", out.stats[1].trades);
        // 3번째 봉(낙폭 12.5% 차단 중)은 건너뛰고 4번째 봉(낙폭 2.5%)에 총자산/2 = 4_875 로 81주.
        assert_eq!(buys[0].quantity, 81);
        assert!(buys[0].time.contains("2024-01-05"), "{}", buys[0].time);
        assert_eq!(out.risk.unwrap().max_drawdown_triggers, 1);
    }

    /// P1-20: US 주당 손절폭이 $1.00 미만이어도 RiskPct 수량을 계산하고, 0/음수/비유한 손절폭만 0주로 거절한다.
    #[test]
    fn risk_pct_sizes_us_stocks_below_one_dollar_risk_per_share() {
        let rule = PositionSizingRule::RiskPct(1.0);
        // US $50 × 1.0% = $0.50 risk/share; 1% of $10,000 = $100 → 200 shares.
        assert_eq!(
            resolve_strategy_sizing(rule, 10_000.0, 10_000.0, 50.0, 1_000, Some(1.0), None, None),
            200
        );
        // US $50 × 1.5% = $0.75 risk/share; 1% of $10,000 = $100 → floor(133.33) = 133.
        assert_eq!(
            resolve_strategy_sizing(rule, 10_000.0, 10_000.0, 50.0, 1_000, Some(1.5), None, None),
            133
        );
        // Non-positive or non-finite stop distance still refuses (0 shares).
        for pct in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                resolve_strategy_sizing(
                    rule,
                    10_000.0,
                    10_000.0,
                    50.0,
                    1_000,
                    Some(pct),
                    None,
                    None
                ),
                0,
                "{pct}"
            );
        }
        assert_eq!(
            resolve_strategy_sizing(rule, 10_000.0, 10_000.0, 50.0, 1_000, None, None, None),
            0
        );
    }

    /// `atr_risk` 와 `volatility_target`: 공용 고정자료 수식이 실제 체결 수량까지 닿고, 자료가 모자라면 진입하지 않는다.
    #[test]
    fn atr_risk_and_volatility_target_size_the_real_fill_and_fail_closed_without_fallback() {
        let hlc = |rows: &[(f64, f64, f64)]| -> Vec<Candle> {
            rows.iter().enumerate().map(|(i, (h, l, c))| Candle::new(day(i as i64), *c, *h, *l, *c, 1e6)).collect()
        };
        let fixture = [(102.0, 98.0, 100.0), (104.0, 99.0, 103.0), (107.0, 101.0, 104.0), (107.0, 102.0, 105.0)];
        let sizing = "  position_sizing: {basis: atr_risk, value: 1, atr_period: 3, atr_multiplier: 2}\n";
        let first_buy = |plan: &RuntimeGraphPlan, candles: Vec<Candle>| -> Option<i64> {
            let req = us_req(&["AAA"], 10_000_000.0, "candle_close");
            let out = ledger(&req, vec![("AAA", candles)], plan, None);
            out.stats[0].trades.iter().find(|t| t.direction == "Buy").map(|t| t.quantity)
        };
        // ATR 5 × 배수 2 = 10, 위험 예산 1% × 1천만 = 10만 → 10_000주(고정자료 base_qty).
        let atr_only = plan(sizing, "{max_open_positions: 1}", 104.5, 1.0);
        assert_eq!(first_buy(&atr_only, hlc(&fixture)), Some(10_000));
        // 변동성 목표(15%, 3봉): 실현 18.278% → 배율 0.8206 → 8_206주.
        let vol = plan(sizing, "{volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 3, max_scale: 1}}", 104.5, 1.0);
        assert_eq!(first_buy(&vol, hlc(&fixture)), Some(8_206));
        // ATR 이 아직 준비되지 않았으면(봉 2개, period 3) 고정 수량·전액으로 폴백하지 않고 진입하지 않는다.
        assert_eq!(first_buy(&atr_only, hlc(&fixture[..2])), None);
        // 같은 가격 → ATR 0 → 진입하지 않는다.
        assert_eq!(first_buy(&plan(sizing, "{max_open_positions: 1}", 99.0, 1.0), hlc(&[(100.0, 100.0, 100.0); 5])), None);
        // 기본 사이징이 정상이어도 0 분산이면 변동성 목표가 진입을 막는다(원래 수량으로 폴백하지 않는다).
        let equity_pct = plan("  position_sizing: {basis: equity_pct, value: 10}\n", "{volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 3, max_scale: 1}}", 50.0, 1.0);
        assert_eq!(first_buy(&equity_pct, flat(&[100.0; 6])), None);
        assert!(first_buy(&equity_pct, flat(&[100.0, 101.0, 100.0, 101.0, 100.0, 101.0])).is_some());
    }

    /// 엔진 경로: 여러 종목 균등 고정 + 위험 규칙은 거절, 한 종목은 같은 원장으로 실행, 위험 규칙이 없으면 진단이 붙지 않는다.
    #[test]
    fn engine_routes_risk_rules_to_the_shared_cash_ledger_or_refuses_them() {
        let risky = plan("", "{max_open_positions: 1}", 50.0, 1.0);
        let calm = plan("", "{}", 50.0, 1.0);
        let data: HashMap<String, Vec<Candle>> =
            [("AAA".to_string(), flat(&[100.0; 4])), ("BBB".to_string(), flat(&[100.0; 4]))].into();
        let run = |symbols: &[&str], allocation: &str, plan: &RuntimeGraphPlan| {
            let mut req = us_req(symbols, 10_000.0, "candle_close");
            req.portfolio_allocation = allocation.into();
            super::super::engine::run(&req, &data, None, None, Some(plan), None)
        };
        let refused = run(&["AAA", "BBB"], "equal_static", &risky).unwrap_err().to_string();
        assert!(refused.contains("공유 현금"), "{refused}");
        assert!(!refused.contains('_'), "사용자 문구에 내부 식별자를 쓰지 않는다: {refused}");
        let single = run(&["AAA"], "equal_static", &risky).unwrap();
        assert!(single.portfolio_risk_summary.is_some());
        assert_eq!(single.trades.iter().filter(|t| t.direction == "Buy").count(), 1);
        let shared = run(&["AAA", "BBB"], "shared_cash", &risky).unwrap();
        // 슬롯 1개: 한 종목만 전액 진입하고 다른 종목은 슬롯이 없어 못 산다.
        assert_eq!(shared.trades.iter().filter(|t| t.direction == "Buy").count(), 1);
        assert!(shared.portfolio_risk_summary.unwrap().max_open_positions_blocks >= 1);
        assert!(run(&["AAA", "BBB"], "shared_cash", &calm).unwrap().portfolio_risk_summary.is_none());
        assert!(run(&["AAA", "BBB"], "equal_static", &calm).unwrap().portfolio_risk_summary.is_none());
    }

    /// O1 + R3: `candle_close` 공유 현금 원장에서 전략 지정가 대기 매수는 `max_open_positions` 를 지키고,
    /// 같은 봉의 대기 지정가 매도가 Pass 1 에서 비운 슬롯을 Pass 2 대기 지정가 매수가 즉시 이어받는다.
    #[test]
    fn o1_r3_shared_cash_limit_orders_respect_max_open_positions_and_free_slot_on_sell() {
        let o1r3_plan = plan(
            "  order: {type: limit, offset_pct: 0, time_in_force: BAR}\n",
            "{max_open_positions: 1}",
            95.0,
            95.0,
        );
        // Bar 0: AAA(100)·BBB(100) 둘 다 매수 신호 → 지정가 100 대기.
        // Bar 1: AAA(100) 체결(슬롯 1 점유), BBB(100) 는 max_open_positions 로 차단.
        // Bar 2: AAA(90) 매도 신호(지정가 90 대기), BBB(100) 매수 신호(지정가 100 대기).
        // Bar 3: Pass 1 에서 AAA 지정가 매도 체결(슬롯 회수) → Pass 2 에서 BBB 지정가 매수 즉시 체결.
        let data = vec![
            ("AAA", flat(&[100.0, 100.0, 90.0, 90.0])),
            ("BBB", flat(&[100.0, 100.0, 100.0, 100.0])),
        ];
        let req = us_req(&["AAA", "BBB"], 10_000.0, "candle_close");
        let out = ledger(&req, data, &o1r3_plan, None);
        assert_eq!(out.stats[0].trades.iter().filter(|t| t.direction == "Buy").count(), 1, "{:?}", out.stats[0].trades);
        assert_eq!(out.stats[0].trades.iter().filter(|t| t.direction == "Sell").count(), 1, "{:?}", out.stats[0].trades);
        let bbb_buys: Vec<_> = out.stats[1].trades.iter().filter(|t| t.direction == "Buy").collect();
        assert_eq!(bbb_buys.len(), 1, "BBB buys only after AAA limit sell frees the slot: {:?}", out.stats[1].trades);
        assert!(bbb_buys[0].time.contains("2024-01-05"), "BBB should fill on bar 3: {}", bbb_buys[0].time);
        assert!(out.risk.unwrap().max_open_positions_blocks >= 1);
        assert_eq!(out.audit.residual(), 0);
    }
}
