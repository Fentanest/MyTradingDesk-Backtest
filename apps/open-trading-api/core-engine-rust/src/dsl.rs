//! Strategy DSL — lightweight expression language used in `.kis.yaml` and
//! builder_state. Mirrors `strategy_core/dsl/*` from the legacy Python codebase.
//!
//! Grammar (recursive-descent):
//!
//!   condition_block := expr (LOGIC expr)*
//!   expr            := operand REL operand
//!                    | operand CROSS operand
//!   operand         := IDENT '(' args ')'        ; indicator call
//!                    | IDENT                     ; price variable: close/open/high/low/volume/change
//!                    | NUMBER
//!   args            := (NUMBER (',' NUMBER)*)?
//!
//!   LOGIC := AND | OR
//!   REL   := > | < | >= | <= | == | !=
//!   CROSS := crosses_above | crosses_below
//!
//! The parser is forgiving with whitespace and case for the keywords (AND/OR/CROSS).
//!
//! Module-wide dead-code suppression is intentionally rejected so the Rust/Python
//! parity surface stays deliberate instead of accumulating hidden parser helpers.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::candle::Candle;
use crate::indicators;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Logic {
    And,
    Or,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum RelOp {
    Gt,
    Lt,
    Ge,
    Le,
    Eq,
    Ne,
    CrossAbove,
    CrossBelow,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Operand {
    Number(f64),
    /// "close" | "open" | "high" | "low" | "volume" | "change"
    Var(String),
    /// e.g. ma(20), rsi(14), bb_upper(20, 2.0)
    Indicator {
        name: String,
        params: Vec<f64>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Expr {
    pub left: Operand,
    pub op: RelOp,
    pub right: Operand,
    #[serde(default)]
    pub compare_scalar: Option<f64>,
    #[serde(default)]
    pub compare_operation: Option<String>,
    #[serde(default)]
    pub candle_offset_bars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Condition {
    pub logic: Logic,
    pub exprs: Vec<Expr>,
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("unexpected end of input")]
    Eof,
    #[error("unexpected token: {0}")]
    Unexpected(String),
    #[error("invalid number: {0}")]
    BadNumber(String),
    #[error("unknown operator: {0}")]
    UnknownOp(String),
}

// ───────────────────────── tokenizer ─────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Number(f64),
    LParen,
    RParen,
    Comma,
    Op(String), // > < >= <= == !=
    KwAnd,
    KwOr,
    KwCrossAbove,
    KwCrossBelow,
}

fn tokenize(input: &str) -> Result<Vec<Tok>, ParseError> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ws if ws.is_whitespace() => {
                chars.next();
            }
            '(' => {
                chars.next();
                out.push(Tok::LParen);
            }
            ')' => {
                chars.next();
                out.push(Tok::RParen);
            }
            ',' => {
                chars.next();
                out.push(Tok::Comma);
            }
            '>' | '<' | '=' | '!' => {
                let mut s = String::new();
                s.push(c);
                chars.next();
                if let Some(&n) = chars.peek() {
                    if n == '=' {
                        s.push(n);
                        chars.next();
                    }
                }
                out.push(Tok::Op(s));
            }
            d if d.is_ascii_digit() || d == '-' || d == '.' => {
                let mut s = String::new();
                s.push(d);
                chars.next();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_digit() || n == '.' {
                        s.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                let v: f64 = s.parse().map_err(|_| ParseError::BadNumber(s.clone()))?;
                out.push(Tok::Number(v));
            }
            a if a.is_ascii_alphabetic() || a == '_' => {
                let mut s = String::new();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphanumeric() || n == '_' {
                        s.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match s.to_lowercase().as_str() {
                    "and" => out.push(Tok::KwAnd),
                    "or" => out.push(Tok::KwOr),
                    "crosses_above" | "cross_above" => out.push(Tok::KwCrossAbove),
                    "crosses_below" | "cross_below" => out.push(Tok::KwCrossBelow),
                    _ => out.push(Tok::Ident(s)),
                }
            }
            other => return Err(ParseError::Unexpected(other.to_string())),
        }
    }
    Ok(out)
}

// ───────────────────────── parser ─────────────────────────

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn expect_lparen(&mut self) -> Result<(), ParseError> {
        match self.bump() {
            Some(Tok::LParen) => Ok(()),
            other => Err(ParseError::Unexpected(format!(
                "expected '(', got {:?}",
                other
            ))),
        }
    }
    fn parse_operand(&mut self) -> Result<Operand, ParseError> {
        match self.bump().ok_or(ParseError::Eof)? {
            Tok::Number(n) => Ok(Operand::Number(n)),
            Tok::Ident(name) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.expect_lparen()?;
                    let mut params = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            match self.bump().ok_or(ParseError::Eof)? {
                                Tok::Number(n) => params.push(n),
                                t => return Err(ParseError::Unexpected(format!("{:?}", t))),
                            }
                            match self.peek() {
                                Some(Tok::Comma) => {
                                    self.bump();
                                }
                                _ => break,
                            }
                        }
                    }
                    match self.bump() {
                        Some(Tok::RParen) => Ok(Operand::Indicator { name, params }),
                        other => Err(ParseError::Unexpected(format!(
                            "expected ')', got {:?}",
                            other
                        ))),
                    }
                } else {
                    Ok(Operand::Var(name))
                }
            }
            other => Err(ParseError::Unexpected(format!("{:?}", other))),
        }
    }
    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        let left = self.parse_operand()?;
        let op = match self.bump().ok_or(ParseError::Eof)? {
            Tok::Op(s) => match s.as_str() {
                ">" => RelOp::Gt,
                "<" => RelOp::Lt,
                ">=" => RelOp::Ge,
                "<=" => RelOp::Le,
                "==" => RelOp::Eq,
                "!=" => RelOp::Ne,
                _ => return Err(ParseError::UnknownOp(s)),
            },
            Tok::KwCrossAbove => RelOp::CrossAbove,
            Tok::KwCrossBelow => RelOp::CrossBelow,
            other => return Err(ParseError::Unexpected(format!("{:?}", other))),
        };
        let right = self.parse_operand()?;
        Ok(Expr { left, op, right, compare_scalar: None, compare_operation: None, candle_offset_bars: 0 })
    }
}

/// Parse one condition block. `default_logic` is used if there is only one expr.
pub fn parse_condition(input: &str, default_logic: Logic) -> Result<Condition, ParseError> {
    let toks = tokenize(input)?;
    if toks.is_empty() {
        return Ok(Condition {
            logic: default_logic,
            exprs: vec![],
        });
    }
    let mut p = Parser { toks, pos: 0 };
    let mut exprs = vec![p.parse_expr()?];
    let mut logic = default_logic;
    while let Some(t) = p.peek().cloned() {
        match t {
            Tok::KwAnd => {
                p.bump();
                logic = Logic::And;
                exprs.push(p.parse_expr()?);
            }
            Tok::KwOr => {
                p.bump();
                logic = Logic::Or;
                exprs.push(p.parse_expr()?);
            }
            other => return Err(ParseError::Unexpected(format!("{:?}", other))),
        }
    }
    Ok(Condition { logic, exprs })
}

// ───────────────────────── pretty-printer ─────────────────────────

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Number(n) => write!(f, "{n}"),
            Operand::Var(v) => write!(f, "{v}"),
            Operand::Indicator { name, params } => {
                let p = params
                    .iter()
                    .map(|v| format!("{v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(f, "{name}({p})")
            }
        }
    }
}

impl fmt::Display for RelOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            RelOp::Gt => ">",
            RelOp::Lt => "<",
            RelOp::Ge => ">=",
            RelOp::Le => "<=",
            RelOp::Eq => "==",
            RelOp::Ne => "!=",
            RelOp::CrossAbove => "crosses_above",
            RelOp::CrossBelow => "crosses_below",
        };
        f.write_str(s)
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.left, self.op, self.right)
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sep = match self.logic {
            Logic::And => " AND ",
            Logic::Or => " OR ",
        };
        let parts: Vec<String> = self.exprs.iter().map(|e| e.to_string()).collect();
        f.write_str(&parts.join(sep))
    }
}

// ───────────────────────── evaluator ─────────────────────────

/// Resolve an Operand against a candle window. Returns the value series aligned
/// to candles (NaN-padded at the front when the indicator can't be computed yet).
pub fn resolve_series(op: &Operand, candles: &[Candle]) -> Vec<f64> {
    resolve_series_with_context(op, candles, None)
}

/// [`resolve_series`] with the per-series market/timeframe context. Only an
/// intraday context (`ctx.is_intraday`) changes `obv`, `*_divergence` and
/// `higher_tf_*` to their finite reference-point definitions; `None` keeps the
/// daily-and-above definition.
pub fn resolve_series_with_context(
    op: &Operand,
    candles: &[Candle],
    ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
) -> Vec<f64> {
    let minute_from = ctx.filter(|c| c.is_intraday).map(|c| c.eval_from);
    match op {
        Operand::Number(n) => vec![*n; candles.len()],
        Operand::Var(name) => candles
            .iter()
            .map(|c| match name.to_lowercase().as_str() {
                "close" | "price" => c.close,
                "open" => c.open,
                "high" => c.high,
                "low" => c.low,
                "volume" => c.volume,
                "change" => c.close - c.open,
                _ => f64::NAN,
            })
            .collect(),
        Operand::Indicator { name, params } => {
            if crate::candlestick::native_warmup(name).is_some() {
                let values = crate::candlestick::series(name, candles);
                let offset = params.first().copied().unwrap_or(0.0) as usize;
                return (0..values.len()).map(|i| i.checked_sub(offset).map_or(f64::NAN, |j| values[j])).collect();
            }
            let close: Vec<f64> = candles.iter().map(|c| c.close).collect();
            let open: Vec<f64> = candles.iter().map(|c| c.open).collect();
            let high: Vec<f64> = candles.iter().map(|c| c.high).collect();
            let low: Vec<f64> = candles.iter().map(|c| c.low).collect();
            let volume: Vec<f64> = candles.iter().map(|c| c.volume).collect();
            let p = |i: usize| params.get(i).copied().unwrap_or(0.0) as usize;
            let pf = |i: usize| params.get(i).copied().unwrap_or(0.0);
            match name.to_lowercase().as_str() {
                "ma" | "sma" => indicators::sma(&close, p(0)),
                "ema" => indicators::ema(&close, p(0)),
                "alma" => indicators::alma(&close, p(0), params.get(1).copied().unwrap_or(6.0), params.get(2).copied().unwrap_or(0.85)),
                "dema" => indicators::dema(&close, p(0)),
                "tema" => indicators::tema(&close, p(0)),
                "t3" => indicators::t3(&close, p(0), params.get(1).copied().unwrap_or(0.7)),
                "hma" => indicators::hma(&close, p(0)),
                "lwma" => indicators::lwma(&close, p(0)),
                "trima" => indicators::trima(&close, p(0)),
                "wma" => indicators::wma(&close, p(0)),
                "kama" => indicators::kama(&close, p(0)),
                "vidya" => indicators::vidya(&close, p(0)),
                "frama" => indicators::frama(candles, p(0)),
                "zlema" => indicators::zlema(&close, p(0)),
                "ao" => indicators::ao(candles, p(0), p(1)),
                "bop" => indicators::bop(candles),
                "cmo" => indicators::cmo(&close, p(0)),
                "coppock" => indicators::coppock(&close, p(0), p(1), p(2)),
                "dpo" => indicators::dpo(&close, p(0)),
                "fisher" => indicators::fisher(candles, p(0)),
                "logr" => indicators::logr(&close, p(0)),
                "trix" => indicators::trix(&close, p(0)),
                "mass_index" => indicators::mass_index(candles, p(0), p(1)),
                "chop" => indicators::chop(candles, p(0)),
                selected @ ("kst" | "kst_signal") => indicators::kst(&close, [p(0), p(1), p(2), p(3)], selected == "kst_signal"),
                selected @ ("ppo" | "ppo_signal" | "ppo_hist") => indicators::ppo(&close, p(0), p(1), selected),
                "schaff" => indicators::schaff(&close, p(0), p(1), p(2)),
                selected @ ("stochrsi" | "stochrsi_k" | "stochrsi_d") => indicators::stochrsi(&close, [p(0), p(1), p(2), p(3)], selected),
                selected @ ("tsi" | "tsi_signal") => indicators::tsi(&close, p(0), p(1), p(2), selected == "tsi_signal"),
                "ultosc" => indicators::ultosc(candles, [p(0), p(1), p(2)]),
                selected @ ("regression" | "regression_slope" | "regression_intercept") => indicators::regression(&close, p(0), selected),
                "rsi" => indicators::rsi(&close, p(0)),
                "roc" | "returns" => indicators::roc(&close, p(0)),
                "momentum" => indicators::momentum(&close, p(0)),
                "macd" => indicators::macd(&close, p(0), p(1), p(2)).macd,
                "macd_signal" => indicators::macd(&close, p(0), p(1), p(2)).signal,
                "macd_hist" => indicators::macd(&close, p(0), p(1), p(2)).hist,
                "bb_upper" => indicators::bbands(&close, p(0), pf(1)).upper,
                "bb_middle" => indicators::bbands(&close, p(0), pf(1)).middle,
                "bb_lower" => indicators::bbands(&close, p(0), pf(1)).lower,
                "bb_percent_b" => indicators::bb_percent_b(&close, p(0), pf(1)),
                "bb_bandwidth" => indicators::bb_bandwidth(&close, p(0), pf(1)),
                "atr" => indicators::atr(&high, &low, &close, p(0)),
                "atr_trailing_stop" => {
                    indicators::atr_trailing_stop(candles, p(0), p(1).max(1), pf(2), p(3).max(1))
                }
                "ad" | "adl" => indicators::ad(candles),
                "adxr" => indicators::adxr(candles, p(0)),
                "cho" => indicators::cho(candles, p(0), p(1)),
                "cmf" => indicators::cmf(candles, p(0)),
                "force" => indicators::force(candles, p(0)),
                selected @ ("kvo" | "kvo_signal") => indicators::kvo(candles, p(0), p(1), p(2), selected == "kvo_signal"),
                "mfi" => indicators::mfi(candles, p(0)),
                "natr" => indicators::natr(candles, p(0)),
                "supertrend" => indicators::supertrend(candles, p(0), pf(1)),
                "supertrend_direction" => indicators::supertrend_direction(candles, p(0), pf(1)),
                selected @ ("adx_plus_di" | "adx_minus_di") => indicators::adx_output(&high, &low, &close, p(0), selected),
                "adx" => indicators::adx(&high, &low, &close, p(0)),
                "sar" => indicators::sar(candles, pf(0), pf(1), pf(2)),
                "ibs" => indicators::ibs(&high, &low, &close),
                "vwap" => indicators::vwap(candles, p(0)),
                "session_vwap" => indicators::session_vwap_with_context(candles, ctx),
                "std" => indicators::stddev(&close, p(0)),
                "variance" => indicators::variance(&close, p(0)),
                "disparity" => indicators::disparity(&close, p(0)),
                "apo" => indicators::apo(&close, p(0), p(1)),
                "midpoint" => indicators::midpoint(&close, p(0)),
                "cci" => indicators::cci(&high, &low, &close, p(0)),
                "williams_r" => indicators::williams_r(&high, &low, &close, p(0)),
                "midprice" => indicators::midprice(&high, &low, p(0)),
                "aroon_up" => indicators::aroon_line(&high, p(0), true),
                "aroon_down" => indicators::aroon_line(&low, p(0), false),
                "aroon" => indicators::aroon(&high, &low, p(0), p(1)),
                "donchian_upper" => indicators::donchian(&high, &low, p(0)).upper,
                "donchian_lower" => indicators::donchian(&high, &low, p(0)).lower,
                "keltner_upper" => indicators::keltner(&high, &low, &close, p(0), pf(1)).upper,
                "keltner_middle" => indicators::keltner(&high, &low, &close, p(0), pf(1)).middle,
                "keltner_lower" => indicators::keltner(&high, &low, &close, p(0), pf(1)).lower,
                "accbands_upper" => indicators::accbands(&high, &low, &close, p(0), pf(1)).upper,
                "accbands_middle" => indicators::accbands(&high, &low, &close, p(0), pf(1)).middle,
                "accbands_lower" => indicators::accbands(&high, &low, &close, p(0), pf(1)).lower,
                "vortex_plus" => indicators::vortex(&high, &low, &close, p(0)).plus,
                "vortex_minus" => indicators::vortex(&high, &low, &close, p(0)).minus,
                "pivot_high" => indicators::pivot(&high, p(0), p(1), true),
                "pivot_low" => indicators::pivot(&low, p(0), p(1), false),
                "obv" => match ctx.filter(|c| c.is_intraday) {
                    Some(c) => indicators::obv_session(candles, c.market_tz),
                    None => indicators::obv(&close, &volume),
                },
                "vwma" => indicators::vwma(&close, &volume, p(0)),
                "eom" => indicators::eom(&high, &low, &volume, p(0), pf(1)),
                "rvi" => indicators::rvi(&open, &high, &low, &close, p(0)),
                "ichimoku_tenkan" => {
                    indicators::ichimoku(&high, &low, &close, p(0), p(1), p(2)).tenkan
                }
                "ichimoku_kijun" => {
                    indicators::ichimoku(&high, &low, &close, p(0), p(1), p(2)).kijun
                }
                "ichimoku_senkou_a" => {
                    indicators::ichimoku(&high, &low, &close, p(0), p(1), p(2)).senkou_a
                }
                "ichimoku_senkou_b" => {
                    indicators::ichimoku(&high, &low, &close, p(0), p(1), p(2)).senkou_b
                }
                "ichimoku_chikou" => {
                    indicators::ichimoku(&high, &low, &close, p(0), p(1), p(2)).chikou
                }
                "augen" => indicators::augen(&close, p(0)),
                "volatility_ind" => indicators::volatility_ind(&close, p(0)),
                "consecutive_up" => indicators::consecutive(&close, true),
                "consecutive_down" => indicators::consecutive(&close, false),
                "volume_sma" => indicators::volume_sma(&volume, p(0)),
                "volume_ema" => indicators::volume_ema(&volume, p(0)),
                "turnover" => indicators::turnover(candles, p(0)),
                "volume_ratio" => indicators::volume_ratio(&volume, p(0), p(1).max(1)),
                "volume_spike" => indicators::volume_spike(&volume, p(0), pf(1)),
                "ema_distance_pct" => indicators::ema_distance_pct(&close, p(0)),
                "ma_gap_pct" => indicators::ma_gap_pct(&close, p(0), p(1)),
                "ma_gap_change_pct" => {
                    indicators::ma_gap_change_pct(&close, p(0), p(1), p(2).max(1))
                }
                "range_compression" => {
                    indicators::range_compression(candles, p(0).max(1), p(1).max(1), p(2).max(1))
                }
                "lower_high_count" => {
                    indicators::lower_high_count(candles, p(0).max(2), p(1).max(1))
                }
                "higher_low_count" => {
                    indicators::higher_low_count(candles, p(0).max(2), p(1).max(1))
                }
                "rsi_regime_bull" => indicators::rsi_regime_bull(&close, p(0), p(1).max(1), pf(2)),
                "rsi_regime_bear" => indicators::rsi_regime_bear(&close, p(0), p(1).max(1), pf(2)),
                "macd_divergence_bull" | "macd_divergence_bear" => indicators::macd_divergence_with(
                    &close,
                    p(0),
                    p(1),
                    p(2),
                    p(3).max(1),
                    p(4).max(2),
                    name.eq_ignore_ascii_case("macd_divergence_bull"),
                    minute_from,
                ),
                "rsi_divergence_bull" | "rsi_divergence_bear" => indicators::rsi_divergence_with(
                    &close,
                    p(0),
                    p(1).max(1),
                    p(2).max(2),
                    name.eq_ignore_ascii_case("rsi_divergence_bull"),
                    minute_from,
                ),
                "stochastic_divergence_bull" | "stochastic_divergence_bear" => {
                    indicators::stochastic_divergence_with(
                        candles,
                        p(0),
                        p(1).max(1),
                        p(2).max(1),
                        p(3).max(2),
                        name.eq_ignore_ascii_case("stochastic_divergence_bull"),
                        minute_from,
                    )
                }
                "adaptive_exit_trail_level" => indicators::adaptive_exit_trail_level(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "adaptive_exit_inhibit_exit" => indicators::adaptive_exit_inhibit_exit(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "adaptive_exit_allow_exit" => indicators::adaptive_exit_allow_exit(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "adaptive_exit_overheat_exit" => indicators::adaptive_exit_overheat_exit(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "adaptive_exit_bull_mode" => indicators::adaptive_exit_bull_mode(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "adaptive_exit_trail_pct" => indicators::adaptive_exit_trail_pct(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3),
                    p(4).max(1),
                    pf(5),
                    pf(6),
                    pf(7),
                    pf(8),
                ),
                "supercycle_regime_active" => indicators::supercycle_regime_active(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3).max(1),
                    pf(4),
                    p(5),
                    p(6),
                    pf(7),
                    p(8),
                    pf(9),
                    pf(10),
                ),
                "supercycle_regime_score" => indicators::supercycle_regime_score(
                    candles,
                    p(0),
                    p(1).max(1),
                    p(2),
                    p(3).max(1),
                    pf(4),
                    p(5),
                    p(6),
                    pf(7),
                    p(8),
                    pf(9),
                    pf(10),
                ),
                "higher_tf_ema" => indicators::higher_tf_ema_with(candles, p(0).max(1), p(1), ctx),
                "higher_tf_rsi_regime_bull" | "higher_tf_rsi_regime_bear" => {
                    indicators::higher_tf_rsi_regime_with(
                        candles,
                        p(0).max(1),
                        p(1),
                        p(2).max(1),
                        pf(3),
                        name.eq_ignore_ascii_case("higher_tf_rsi_regime_bull"),
                        ctx,
                    )
                }
                selected @ ("stoch_k" | "stoch_d") => {
                    let d_period = if params.len() >= 2 { p(1).max(1) } else { 3 };
                    let smooth_k = if params.len() >= 3 { p(2).max(1) } else { 1 };
                    let (k, d) = indicators::stoch_slow(&high, &low, &close, p(0), d_period, smooth_k);
                    if selected == "stoch_k" { k } else { d }
                }
                "highest" | "max" | "maximum" => indicators::rolling_high(&close, p(0)),
                "lowest" | "min" | "minimum" => indicators::rolling_low(&close, p(0)),
                // offset 0 keeps the current bar in the window (e.g. the `maximum`
                // indicator with source=high); offset >= 1 drops the most recent
                // bar(s) for a "prior N bars" reference.
                "highest_high" => indicators::shifted_rolling_high(&high, p(0), p(1)),
                "lowest_low" => indicators::shifted_rolling_low(&low, p(0), p(1)),
                "opening_range_high" => indicators::opening_range_high(candles, p(0).max(1)),
                "opening_range_low" => indicators::opening_range_low(candles, p(0).max(1)),
                "opening_range_mid" => indicators::opening_range_mid(candles, p(0).max(1)),
                "opening_range_range_pct" => {
                    indicators::opening_range_range_pct(candles, p(0).max(1))
                }
                "time_window_guard_allow_entry" => indicators::time_window_guard_allow_entry(
                    candles,
                    p(0),
                    p(1),
                    p(2),
                    pf(3) >= 0.5,
                ),
                "time_window_guard_force_exit" => indicators::time_window_guard_force_exit(
                    candles,
                    p(0),
                    p(1),
                    p(2),
                    pf(3) >= 0.5,
                ),
                "time_window_guard_overnight_allowed" => {
                    indicators::time_window_guard_overnight_allowed(
                        candles,
                        p(0),
                        p(1),
                        p(2),
                        pf(3) >= 0.5,
                    )
                }
                "high_pullback_level" => {
                    indicators::high_pullback_level(&high, p(0), p(1).max(1), pf(2))
                }
                "low_rebound_level" => {
                    indicators::low_rebound_level(&low, p(0), p(1).max(1), pf(2))
                }
                "high_breakout_level" => {
                    indicators::high_breakout_level(&high, p(0), p(1).max(1), pf(2))
                }
                _ => vec![f64::NAN; candles.len()],
            }
        }
    }
}

/// Evaluate one Expr at the last bar of `candles`. Returns Some(bool) or None
/// when either side is NaN (not enough history yet).
pub fn eval_expr(expr: &Expr, candles: &[Candle]) -> Option<bool> {
    if candles.is_empty() {
        return None;
    }
    let i = (candles.len() - 1).checked_sub(expr.candle_offset_bars)?;
    let l = resolve_series(&expr.left, candles);
    let r: Vec<_> = resolve_series(&expr.right, candles).into_iter().map(|v|
        crate::parser::normalization::apply_scalar(v, expr.compare_scalar, expr.compare_operation.as_deref())).collect();
    if !l[i].is_finite() || !r[i].is_finite() {
        return None;
    }
    Some(match expr.op {
        RelOp::Gt => l[i] > r[i],
        RelOp::Lt => l[i] < r[i],
        RelOp::Ge => l[i] >= r[i],
        RelOp::Le => l[i] <= r[i],
        RelOp::Eq => (l[i] - r[i]).abs() < 1e-9,
        RelOp::Ne => (l[i] - r[i]).abs() >= 1e-9,
        RelOp::CrossAbove => {
            if i == 0 || !l[i - 1].is_finite() || !r[i - 1].is_finite() {
                return None;
            }
            l[i - 1] <= r[i - 1] && l[i] > r[i]
        }
        RelOp::CrossBelow => {
            if i == 0 || !l[i - 1].is_finite() || !r[i - 1].is_finite() {
                return None;
            }
            l[i - 1] >= r[i - 1] && l[i] < r[i]
        }
    })
}

/// Evaluate a full condition block at the last bar.
pub fn eval_condition(cond: &Condition, candles: &[Candle]) -> Option<bool> {
    if cond.exprs.is_empty() {
        return Some(false);
    }
    // Three-valued (Kleene) logic: an unknown operand (`None`) must not hide a
    // decisive one (`true` for OR, `false` for AND).
    let (decisive, neutral) = match cond.logic {
        Logic::Or => (true, false),
        Logic::And => (false, true),
    };
    let mut unknown = false;
    for e in &cond.exprs {
        match eval_expr(e, candles) {
            Some(v) if v == decisive => return Some(decisive),
            Some(_) => {}
            None => unknown = true,
        }
    }
    if unknown {
        None
    } else {
        Some(neutral)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle::Candle;

    fn c(v: f64) -> Candle {
        Candle {
            ts: 0,
            open: v,
            high: v,
            low: v,
            close: v,
            volume: 0.0,
        }
    }

    #[test]
    fn tokenize_simple() {
        // ma ( 20 ) crosses_above close AND rsi ( 14 ) < 30
        //  0 1 2  3       4         5    6  7  8 9 10 11 12
        let t = tokenize("ma(20) crosses_above close AND rsi(14) < 30").unwrap();
        assert!(matches!(t[0], Tok::Ident(_)));
        assert!(matches!(t[4], Tok::KwCrossAbove));
        assert!(matches!(t[6], Tok::KwAnd));
    }

    #[test]
    fn parse_and_print() {
        let c = parse_condition("ma(20) > close AND rsi(14) < 30", Logic::And).unwrap();
        assert_eq!(c.exprs.len(), 2);
        let printed = c.to_string();
        assert!(printed.contains("AND"));
        assert!(printed.contains("ma(20)"));
    }

    #[test]
    fn eval_simple_gt() {
        let cond = parse_condition("close > 50", Logic::And).unwrap();
        let candles: Vec<Candle> = vec![c(40.0), c(60.0)];
        assert_eq!(eval_condition(&cond, &candles), Some(true));
    }

    #[test]
    fn eval_cross_above() {
        let cond = parse_condition("ma(2) crosses_above ma(3)", Logic::And).unwrap();
        // Construct prices where MA(2) crosses above MA(3)
        let prices = [1.0, 2.0, 1.0, 2.0, 5.0, 6.0];
        let candles: Vec<Candle> = prices.iter().map(|v| c(*v)).collect();
        // At bar 4 MA2=3.5 crosses MA3=8/3 after MA2=1.5 < MA3=5/3.
        assert_eq!(eval_condition(&cond, &candles[..5]), Some(true));
        // At bar 5 both current and previous MA2 are above MA3: no new cross.
        assert_eq!(eval_condition(&cond, &candles), Some(false));
    }

    fn kleene(logic: Logic, a: &str, b: &str) -> Option<bool> {
        // `ma(50)` has no value on a 3-bar series, so the operand is unknown.
        let cond = Condition {
            logic,
            exprs: vec![
                parse_condition(a, Logic::And).unwrap().exprs.remove(0),
                parse_condition(b, Logic::And).unwrap().exprs.remove(0),
            ],
        };
        let candles: Vec<Candle> = vec![c(10.0), c(10.0), c(10.0)];
        eval_condition(&cond, &candles)
    }

    #[test]
    fn kleene_or_and_three_valued() {
        let (t, f, n) = ("close > 5", "close < 5", "ma(50) > 1");
        assert_eq!(kleene(Logic::Or, t, n), Some(true));
        assert_eq!(kleene(Logic::Or, n, t), Some(true));
        assert_eq!(kleene(Logic::Or, f, n), None);
        assert_eq!(kleene(Logic::Or, f, f), Some(false));
        assert_eq!(kleene(Logic::And, f, n), Some(false));
        assert_eq!(kleene(Logic::And, n, f), Some(false));
        assert_eq!(kleene(Logic::And, t, n), None);
        assert_eq!(kleene(Logic::And, t, t), Some(true));
    }

    #[test]
    fn empty_returns_false() {
        let cond = Condition {
            logic: Logic::And,
            exprs: vec![],
        };
        let candles: Vec<Candle> = vec![c(1.0)];
        assert_eq!(eval_condition(&cond, &candles), Some(false));
    }

    #[test]
    fn highest_high_offset_zero_includes_current_bar() {
        // Highs 10, 12, 11, 15 (the last bar is the high). offset 0 keeps the
        // current bar in the window → 15; offset 1 drops it → 12. Pre-fix, the
        // `.max(1)` clamp forced offset 0 to behave like offset 1, which would make
        // this comparison false. Same idea guards lowest_low(.,0) on the low side.
        let candle = |h: f64, l: f64| Candle {
            ts: 0,
            open: h,
            high: h,
            low: l,
            close: h,
            volume: 0.0,
        };
        let candles: Vec<Candle> = vec![
            candle(10.0, 9.0),
            candle(12.0, 8.0),
            candle(11.0, 7.0),
            candle(15.0, 6.0),
        ];
        let cond = parse_condition("highest_high(2,0) > highest_high(2,1)", Logic::And).unwrap();
        assert_eq!(eval_condition(&cond, &candles), Some(true));
        // low side: lowest_low(2,0)=min(low[2]=7, low[3]=6)=6 < lowest_low(2,1)=min(8,7)=7
        let cond_low = parse_condition("lowest_low(2,0) < lowest_low(2,1)", Logic::And).unwrap();
        assert_eq!(eval_condition(&cond_low, &candles), Some(true));
    }
}
