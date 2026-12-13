//! SPL 1.2 protection contract. This file is the S1 canonical copy for S3.
//! No watch-bot, replay, calendar, or broker types: caller supplies completed
//! bars in settlement order, rounded display prices, and its own ledger/intent count.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProtectConfig {
    pub trail: Option<TrailConfig>,
    pub protect: Option<ProfitConfig>,
    pub regime: Option<RegimeConfig>,
}
impl ProtectConfig {
    pub fn enabled(&self) -> bool {
        self.trail.is_some() || self.protect.is_some()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrailConfig {
    #[serde(default)]
    pub percent: f64,
    pub bull_percent: Option<f64>,
    pub activation_profit_pct: Option<f64>,
    /// ATR trailing (S2): both set => trail line = peak - ATR * multiplier.
    #[serde(default)]
    pub atr_period: Option<usize>,
    #[serde(default)]
    pub atr_multiplier: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfitConfig {
    pub activation_profit_pct: f64,
    pub protect_profit_pct: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegimeConfig {
    pub bull_floor: f64,
    pub regime_lookback: usize,
    pub rsi_period: usize,
    pub trend_period: usize,
    pub bull_sell_fraction: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtectGap {
    pub from_ts: i64,
    pub to_ts: Option<i64>,
    pub reason: String,
    pub since: i64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LevelSource {
    Trail,
    Protect,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LatchReason {
    ProtectTrail,
    ProtectProfit,
}
impl LatchReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProtectTrail => "PROTECT_TRAIL",
            Self::ProtectProfit => "PROTECT_PROFIT",
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProtectState {
    pub cursor_ts: Option<i64>,
    pub gap: Option<ProtectGap>,
    pub peak: Option<f64>,
    pub trail_armed: bool,
    pub protect_armed: bool,
    pub protect_line: Option<f64>,
    pub exit_level: Option<f64>,
    pub exit_level_source: Option<LevelSource>,
    pub latched: bool,
    pub latch_reason: Option<LatchReason>,
    pub latch_bar_ts: Option<i64>,
}
#[derive(Debug, Clone, Copy)]
pub struct LedgerView {
    pub qty: i64,
    pub cost: i64,
    pub scale: i64,
}
impl LedgerView {
    pub fn average(self) -> Option<f64> {
        (self.qty > 0).then(|| self.cost as f64 / (self.qty as f64 * self.scale as f64))
    }
}
#[derive(Debug, Clone, Copy)]
pub struct BarInput {
    pub ts: i64,
    pub settled_at: i64,
    /// Completed-bar high (U3: peak is advanced from the confirmed bar high).
    pub high: f64,
    pub close: f64,
    pub bull: Option<bool>,
    /// Wilder ATR at this completed bar; `None` while warming up.
    pub atr: Option<f64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct BarOutcome {
    pub peak: Option<f64>,
    pub trail_armed: bool,
    pub protect_armed: bool,
    pub trail_line: Option<f64>,
    pub protect_line: Option<f64>,
    pub exit_level: Option<f64>,
    pub exit_level_source: Option<LevelSource>,
    pub latched: bool,
    pub latch_reason: Option<LatchReason>,
    pub bull: Option<bool>,
}
fn outcome(state: &ProtectState, trail_line: Option<f64>, bull: Option<bool>) -> BarOutcome {
    BarOutcome {
        peak: state.peak,
        trail_armed: state.trail_armed,
        protect_armed: state.protect_armed,
        trail_line,
        protect_line: state.protect_line,
        exit_level: state.exit_level,
        exit_level_source: state.exit_level_source,
        latched: state.latched,
        latch_reason: state.latch_reason,
        bull,
    }
}

pub fn on_bar(
    config: &ProtectConfig,
    state: &mut ProtectState,
    ledger: LedgerView,
    bar: BarInput,
) -> BarOutcome {
    // Calendar completion and gap detection belong to the caller. Refuse duplicate
    // cursor writes; quantity-zero must leave cursor and pending latch untouched.
    if !config.enabled()
        || ledger.qty <= 0
        || state.gap.is_some()
        || state.cursor_ts.is_some_and(|cursor| bar.ts <= cursor)
    {
        return outcome(state, None, bar.bull);
    }
    debug_assert!(bar.settled_at >= bar.ts);
    state.cursor_ts = Some(bar.ts);
    let bar_high = if bar.high.is_finite() { bar.high.max(bar.close) } else { bar.close };
    let peak = state.peak.unwrap_or(bar_high).max(bar_high);
    state.peak = Some(peak);
    let average = ledger.average().expect("positive quantity");
    let mut trail_line = None;
    if let Some(trail) = &config.trail {
        if trail
            .activation_profit_pct
            .is_none_or(|a| peak >= average * (1.0 + a / 100.0))
        {
            state.trail_armed = true;
        }
        if state.trail_armed {
            if let (Some(_), Some(multiplier)) = (trail.atr_period, trail.atr_multiplier) {
                // Warm-up / NaN / non-positive ATR never produces a line (no false exit).
                trail_line = bar
                    .atr
                    .filter(|a| a.is_finite() && *a > 0.0)
                    .map(|a| peak - a * multiplier);
            } else {
                let width = if bar.bull == Some(true) {
                    trail.bull_percent.unwrap_or(trail.percent)
                } else {
                    trail.percent
                };
                trail_line = Some(peak * (1.0 - width / 100.0));
            }
        }
    }
    if let Some(protect) = &config.protect {
        if !state.protect_armed && peak >= average * (1.0 + protect.activation_profit_pct / 100.0) {
            state.protect_armed = true;
            state.protect_line = Some(average * (1.0 + protect.protect_profit_pct / 100.0));
        }
    }
    for (line, source) in [
        (trail_line, LevelSource::Trail),
        (state.protect_line, LevelSource::Protect),
    ] {
        if let Some(line) = line {
            if state.exit_level.is_none_or(|level| line > level) {
                state.exit_level = Some(line);
                state.exit_level_source = Some(source);
            }
        }
    }
    if !state.latched && state.exit_level.is_some_and(|level| bar.close <= level) {
        state.latched = true;
        state.latch_reason = state.exit_level_source.map(|source| match source {
            LevelSource::Trail => LatchReason::ProtectTrail,
            LevelSource::Protect => LatchReason::ProtectProfit,
        });
        state.latch_bar_ts = Some(bar.ts);
    }
    outcome(state, trail_line, bar.bull)
}
#[derive(Debug, Clone, Copy)]
pub enum FillSide {
    Buy,
    Sell,
}
pub fn on_fill(
    state: &mut ProtectState,
    side: FillSide,
    qty_after: i64,
    fill_price: f64,
    is_entry: bool,
) {
    if qty_after == 0 {
        let cursor_ts = state.cursor_ts;
        let latched = state.latched;
        let latch_reason = state.latch_reason;
        let latch_bar_ts = state.latch_bar_ts;
        *state = ProtectState {
            cursor_ts,
            latched,
            latch_reason,
            latch_bar_ts,
            ..Default::default()
        };
    } else if matches!(side, FillSide::Buy) && is_entry {
        state.peak = Some(fill_price);
    }
}
pub fn settle_latch(state: &mut ProtectState, qty: i64, unresolved_intents: usize) -> bool {
    if !state.latched || qty != 0 || unresolved_intents != 0 {
        return false;
    }
    state.latched = false;
    state.latch_reason = None;
    state.latch_bar_ts = None;
    true
}
pub fn bull_sell_qty(
    config: &ProtectConfig,
    bull: Option<bool>,
    remaining: i64,
    original: i64,
) -> i64 {
    match config
        .regime
        .as_ref()
        .and_then(|r| r.bull_sell_fraction)
        .filter(|_| bull == Some(true))
    {
        Some(f) => original.min(((f * remaining as f64).floor() as i64).max(1)),
        None => original,
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub struct RegimeValue {
    pub bull: Option<bool>,
    pub rsi: Option<f64>,
    pub rsi_min_lookback: Option<f64>,
    pub ema: Option<f64>,
}
/// SMA-seeded EMA and Wilder RSI, beginning at the supplied series' first bar.
/// No adaptive_guard high-window prerequisite. First ready index=max(p+L-1,T-1).
pub fn bull_regime(config: &RegimeConfig, closes: &[f64]) -> Vec<RegimeValue> {
    let mut out = vec![RegimeValue::default(); closes.len()];
    let (p, l, t) = (
        config.rsi_period,
        config.regime_lookback,
        config.trend_period,
    );
    if p == 0 || l == 0 || t == 0 {
        return out;
    }
    let (mut gain, mut loss, mut ema) = (0.0, 0.0, 0.0);
    for i in 0..closes.len() {
        if i + 1 == t {
            ema = closes[..t].iter().sum::<f64>() / t as f64;
        } else if i >= t {
            let k = 2.0 / (t as f64 + 1.0);
            ema = closes[i] * k + ema * (1.0 - k);
        }
        if i + 1 >= t {
            out[i].ema = Some(ema);
        }
        if i > 0 {
            let d = closes[i] - closes[i - 1];
            if i <= p {
                gain += d.max(0.0);
                loss += (-d).max(0.0);
                if i == p {
                    gain /= p as f64;
                    loss /= p as f64;
                }
            } else {
                gain = (gain * (p - 1) as f64 + d.max(0.0)) / p as f64;
                loss = (loss * (p - 1) as f64 + (-d).max(0.0)) / p as f64;
            }
            if i >= p {
                out[i].rsi = Some(if loss == 0.0 {
                    100.0
                } else {
                    100.0 - 100.0 / (1.0 + gain / loss)
                });
            }
        }
        if i >= p && i - p >= l - 1 {
            let minimum = out[i + 1 - l..=i]
                .iter()
                .filter_map(|v| v.rsi)
                .fold(f64::INFINITY, f64::min);
            out[i].rsi_min_lookback = Some(minimum);
            if i + 1 >= t {
                out[i].bull = Some(minimum >= config.bull_floor && closes[i] >= ema);
            }
        }
    }
    out
}
