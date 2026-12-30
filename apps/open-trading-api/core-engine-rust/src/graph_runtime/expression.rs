use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::Value;

use super::is_price_field;
use crate::candle::Candle;

pub(crate) mod c1_checked;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    String(String),
    Ident(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Op(&'static str),
}

#[derive(Debug, Clone)]
enum Expr {
    Literal(Value),
    Symbol(String),
    Unary {
        op: &'static str,
        expr: Box<Expr>,
    },
    Binary {
        left: Box<Expr>,
        op: &'static str,
        right: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    /// `base[index]` — a bar-offset reference. `index` is measured back from the
    /// most recent bar: `[0]` is the current (possibly forming) bar, `[1]` the
    /// previous one, `[n]` n bars back. Only price fields and indicators are
    /// indexable; `state`/`params` indexing resolves to null.
    Indexed {
        base: String,
        index: Box<Expr>,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct ExpressionContext<'a> {
    /// Full bar history; the last element is the current (possibly forming) bar.
    pub candles: &'a [Candle],
    pub state: &'a BTreeMap<String, Value>,
    pub params: &'a BTreeMap<String, Value>,
    /// Indicator alias -> full value series aligned with `candles`.
    pub indicator_series: &'a HashMap<String, Vec<f64>>,
    /// Per-symbol fundamentals (canonical_name -> value, ratios in percent) read
    /// via the `fund.*` source (개선계획 테마 E §1.5 Layer 1). A missing field
    /// resolves to null; note the evaluator coerces null to 0 in comparisons, so a
    /// `fund.per < 15`-style screen on a symbol with no data would pass — value
    /// screens should guard presence, e.g. `fund.per > 0 && fund.per < 15`.
    pub fundamentals: &'a BTreeMap<String, f64>,
    /// Current bar cursor inside `candles`. Helper functions like `highest()` and
    /// `pivot_low()` rewind this cursor to re-evaluate the same expression at
    /// historical bars without reparsing the source expression.
    pub cursor: usize,
}

impl<'a> ExpressionContext<'a> {
    fn current_index(&self) -> Option<usize> {
        (!self.candles.is_empty() && self.cursor < self.candles.len()).then_some(self.cursor)
    }

    fn with_cursor(&self, cursor: usize) -> Self {
        Self {
            candles: self.candles,
            state: self.state,
            params: self.params,
            indicator_series: self.indicator_series,
            fundamentals: self.fundamentals,
            cursor,
        }
    }

    /// Resolve a `fund.<field>` source (delegates to the shared
    /// [`fundamental_value`] so the operand-condition path resolves identically).
    fn resolve_fundamental(&self, field: &str) -> Value {
        let close = self.current_index().map(|index| self.candles[index].close);
        fundamental_value(field, self.fundamentals, close)
            .map(Value::from)
            .unwrap_or(Value::Null)
    }

    fn eval_at_offset(&self, expr: &Expr, offset: usize) -> Result<Value, String> {
        let Some(current) = self.current_index() else {
            return Ok(Value::Null);
        };
        if offset > current {
            return Ok(Value::Null);
        }
        eval_expr(expr, &self.with_cursor(current - offset))
    }

    fn numeric_window(&self, expr: &Expr, window: usize) -> Result<Vec<f64>, String> {
        if window == 0 {
            return Ok(Vec::new());
        }
        let Some(current) = self.current_index() else {
            return Ok(Vec::new());
        };
        let count = window.min(current + 1);
        let mut values = Vec::with_capacity(count);
        for offset in 0..count {
            let value = self.eval_at_offset(expr, offset)?;
            if let Some(number) = number(&value).filter(|candidate| candidate.is_finite()) {
                values.push(number);
            }
        }
        Ok(values)
    }

    /// A price field value `offset` bars back from the most recent bar.
    fn price_at(&self, field: &str, offset: usize) -> Option<f64> {
        let current = self.current_index()?;
        if offset > current {
            return None;
        }
        let candle = &self.candles[current - offset];
        Some(match field {
            "close" | "price" => candle.close,
            "open" => candle.open,
            "high" => candle.high,
            "low" => candle.low,
            "volume" => candle.volume,
            "change" => candle.close - candle.open,
            _ => return None,
        })
    }

    /// An indicator value `offset` bars back from the most recent bar.
    fn indicator_at(&self, alias: &str, offset: usize) -> Option<f64> {
        let series = self.indicator_series.get(alias)?;
        let current = self.current_index()?;
        if current >= series.len() || offset > current {
            return None;
        }
        let value = series[current - offset];
        value.is_finite().then_some(value)
    }

    /// Bars belonging to the selected market/session trading date as the most
    /// recent bar. US daytime wraps ET midnight into one trading date. For US
    /// intraday input only bars inside the selected session window count, and a
    /// current bar outside that window has no session (`session.*` convention).
    fn session_bars(&self) -> Vec<&Candle> {
        let Some(current) = self.current_index() else {
            return Vec::new();
        };
        let upto_current = &self.candles[..=current];
        let Some(last) = upto_current.last() else {
            return Vec::new();
        };
        if !in_selected_us_session(last.ts, self.state) {
            return Vec::new();
        }
        let day = session_day_key(last.ts, self.state);
        upto_current
            .iter()
            .filter(|candle| {
                session_day_key(candle.ts, self.state) == day
                    && in_selected_us_session(candle.ts, self.state)
            })
            .collect()
    }

    /// Opening-range high/low over the first `minutes` minutes of the current
    /// session — the classic ORB (opening range breakout) reference.
    fn opening_range(&self, minutes: f64, want_high: bool) -> Value {
        let bars = self.session_bars();
        let Some(first) = bars.first() else {
            return Value::Null;
        };
        if !minutes.is_finite() || minutes <= 0.0 {
            return Value::Null;
        }
        let window = (minutes * 60.0) as i64;
        let start = first.ts;
        let mut extreme: Option<f64> = None;
        for bar in bars {
            if bar.ts - start >= window {
                break;
            }
            let value = if want_high { bar.high } else { bar.low };
            extreme = Some(match extreme {
                Some(current) if want_high => current.max(value),
                Some(current) => current.min(value),
                None => value,
            });
        }
        extreme.map(Value::from).unwrap_or(Value::Null)
    }

    /// ISO weekday (1 = Monday .. 7 = Sunday) of the current bar's trading date.
    fn weekday_value(&self) -> Value {
        use chrono::Datelike;
        self.current_index()
            .and_then(|index| session_trading_date(self.candles[index].ts, self.state))
            .map(|date| Value::from(date.weekday().number_from_monday() as f64))
            .unwrap_or(Value::Null)
    }

    fn resolve_session(&self, field: &str) -> Value {
        let Some(current) = self.current_index() else {
            return Value::Null;
        };
        session_field_value_with_state(&self.candles[..=current], field, self.state)
            .map(Value::from)
            .unwrap_or(Value::Null)
    }

    fn resolve_position(&self, field: &str) -> Value {
        let position_state = self
            .state
            .get("position_state")
            .and_then(Value::as_str)
            .unwrap_or("flat");
        if position_state == "flat" {
            return Value::Null;
        }
        let state_num = |key: &str| -> Option<f64> {
            match self.state.get(key) {
                Some(Value::Number(n)) => n.as_f64().filter(|v| v.is_finite()),
                Some(Value::String(s)) => s.parse::<f64>().ok().filter(|v| v.is_finite()),
                _ => None,
            }
        };
        match field {
            "entry_price" => state_num("entry_price")
                .filter(|v| *v > 0.0)
                .map(Value::from)
                .unwrap_or(Value::Null),
            "first_entry_price" => state_num("first_entry_price")
                .filter(|v| *v > 0.0)
                .map(Value::from)
                .unwrap_or(Value::Null),
            "quantity" => state_num("position_qty")
                .filter(|v| *v > 0.0)
                .map(Value::from)
                .unwrap_or(Value::Null),
            "highest_price" => state_num("highest_since_entry")
                .filter(|v| *v > 0.0)
                .map(Value::from)
                .unwrap_or(Value::Null),
            "lowest_price" => state_num("lowest_since_entry")
                .filter(|v| *v > 0.0)
                .map(Value::from)
                .unwrap_or(Value::Null),
            "pnl_pct" => {
                let (Some(close), Some(entry)) = (
                    self.price_at("close", 0),
                    state_num("entry_price").filter(|v| *v > 0.0),
                ) else {
                    return Value::Null;
                };
                let pct = ((close - entry) / entry) * 100.0;
                if pct.is_finite() {
                    Value::from(pct)
                } else {
                    Value::Null
                }
            }
            "bars_held" => {
                let (Some(current), Some(entry_time)) = (self.current_index(), state_num("entry_time")) else {
                    return Value::Null;
                };
                let entry_ts = entry_time as i64;
                let held = self.candles[..=current]
                    .iter()
                    .filter(|bar| bar.ts > entry_ts)
                    .count() as f64;
                Value::from(held)
            }
            _ => Value::Null,
        }
    }
}

pub const POSITION_EXPRESSION_FIELDS: [&str; 7] = [
    "bars_held",
    "pnl_pct",
    "entry_price",
    "first_entry_price",
    "quantity",
    "highest_price",
    "lowest_price",
];

fn validate_expr_symbols(expr: &Expr) -> Result<(), String> {
    match expr {
        Expr::Literal(_) => Ok(()),
        Expr::Symbol(name) => {
            if let Some(field) = name.strip_prefix("position.") {
                if !POSITION_EXPRESSION_FIELDS.contains(&field) {
                    return Err(format!("UNKNOWN_POSITION_FIELD: {name}"));
                }
            }
            Ok(())
        }
        Expr::Indexed { base, index } => {
            if let Some(field) = base.strip_prefix("position.") {
                if !POSITION_EXPRESSION_FIELDS.contains(&field) {
                    return Err(format!("UNKNOWN_POSITION_FIELD: {base}"));
                }
            }
            validate_expr_symbols(index)
        }
        Expr::Unary { expr, .. } => validate_expr_symbols(expr),
        Expr::Binary { left, right, .. } => {
            validate_expr_symbols(left)?;
            validate_expr_symbols(right)
        }
        Expr::Call { args, .. } => {
            for arg in args {
                validate_expr_symbols(arg)?;
            }
            Ok(())
        }
    }
}

/// Single source of truth for the trading date of a bar: selected-zone local
/// date, US `daytime` rolling to the next date from 20:00 local, daily bars on
/// their UTC date. Shared by `session_day_key`, `weekday()`, and calendar operands.
pub(super) fn session_trading_date(ts: i64, state: &BTreeMap<String, Value>) -> Option<chrono::NaiveDate> {
    use chrono::{TimeZone, Timelike};
    let zone = state
        .get("__n2_session_timezone")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Asia::Seoul);
    let session = state
        .get("__n2_market_session")
        .and_then(Value::as_str)
        .unwrap_or("J");
    let utc = chrono::Utc.timestamp_opt(ts, 0).single()?;
    if state.get("__historical_date_bars").and_then(Value::as_bool) == Some(true) {
        return Some(utc.date_naive());
    }
    let local = utc.with_timezone(&zone);
    let date = local.date_naive();
    if session == "daytime" && local.hour() * 60 + local.minute() >= 20 * 60 {
        return date.succ_opt();
    }
    Some(date)
}

fn session_day_key(ts: i64, state: &BTreeMap<String, Value>) -> String {
    use chrono::Datelike;
    session_trading_date(ts, state)
        .map(|date| format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day()))
        .unwrap_or_default()
}

/// US intraday bars arrive as one chronological pre/regular/after line. `session.*`
/// aggregates only bars whose start lies in the selected session window.
/// Non-US or non-intraday inputs (no US session code/timezone) are untouched.
fn in_selected_us_session(ts: i64, state: &BTreeMap<String, Value>) -> bool {
    use chrono::Timelike;
    if state.get("__historical_date_bars").and_then(Value::as_bool) == Some(true)
        || state.get("__n2_session_timezone").and_then(Value::as_str) != Some("America/New_York")
    {
        return true;
    }
    let Some(code) = state.get("__n2_market_session").and_then(Value::as_str) else {
        return true;
    };
    if !crate::us_session::WINDOWS.iter().any(|window| window.code == code) {
        return true;
    }
    let start = crate::us_session::local_naive_from_epoch(ts);
    let minute = (start.hour() * 60 + start.minute()) as i32;
    crate::us_session::WINDOWS
        .iter()
        .any(|window| window.code == code && (window.start_min..window.end_min).contains(&minute))
}

// Tokenize execution expressions so quoted descriptions are not mistaken for sources.
pub(crate) fn references_namespace(input: &str, prefix: &str) -> bool {
    tokenize(input).is_ok_and(|tokens| tokens.iter().any(|token| {
        matches!(token, Token::Ident(name) if name.starts_with(prefix))
    }))
}

/// Each element is the cumulative value visible at that completed bar, never a
/// copy of the last aggregate. Input is already scoped by the selected loader.
pub(crate) fn historical_session_series(
    candles: &[Candle], field: &str, state: &BTreeMap<String, Value>,
) -> Vec<f64> {
    let mut day = String::new();
    let mut aggregate: Option<Candle> = None;
    let mut turnover = 0.0;
    candles.iter().map(|bar| {
        if !in_selected_us_session(bar.ts, state) {
            return f64::NAN;
        }
        let key = session_day_key(bar.ts, state);
        if key != day || aggregate.is_none() {
            day = key;
            aggregate = Some(*bar);
            turnover = bar.close * bar.volume;
        } else if let Some(total) = aggregate.as_mut() {
            total.high = total.high.max(bar.high);
            total.low = total.low.min(bar.low);
            total.close = bar.close;
            total.volume += bar.volume;
            turnover += bar.close * bar.volume;
        }
        let total = aggregate.as_ref().expect("current bar initializes aggregate");
        let value = match field {
            "open" => total.open,
            "high" => total.high,
            "low" => total.low,
            "close" => total.close,
            "volume" => total.volume,
            "value" | "turnover" => turnover,
            "change_pct" if total.open.abs() >= 1e-9 => (total.close / total.open - 1.0) * 100.0,
            _ => f64::NAN,
        };
        if value.is_finite() { value } else { f64::NAN }
    }).collect()
}

fn describe_token(token: &Token) -> String {
    match token {
        Token::Number(v) => format!("number `{v}`"),
        Token::String(v) => format!("string \"{v}\""),
        Token::Ident(v) => format!("`{v}`"),
        Token::LParen => "`(`".into(),
        Token::RParen => "`)`".into(),
        Token::LBracket => "`[`".into(),
        Token::RBracket => "`]`".into(),
        Token::Comma => "`,`".into(),
        Token::Op(op) => format!("`{op}`"),
    }
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    Ok(tokenize_spanned(input)?.into_iter().map(|(token, _)| token).collect())
}

/// Tokens paired with their starting character position (0-based) in `input`.
fn tokenize_spanned(input: &str) -> Result<Vec<(Token, usize)>, String> {
    let mut out: Vec<(Token, usize)> = Vec::new();
    let chars = input.chars().collect::<Vec<_>>();
    let mut index = 0usize;
    while index < chars.len() {
        let current = chars[index];
        let tok_start = index;
        if current.is_whitespace() {
            index += 1;
            continue;
        }
        if current == '(' {
            out.push((Token::LParen, tok_start));
            index += 1;
            continue;
        }
        if current == ')' {
            out.push((Token::RParen, tok_start));
            index += 1;
            continue;
        }
        if current == '[' {
            out.push((Token::LBracket, tok_start));
            index += 1;
            continue;
        }
        if current == ']' {
            out.push((Token::RBracket, tok_start));
            index += 1;
            continue;
        }
        if current == ',' {
            out.push((Token::Comma, tok_start));
            index += 1;
            continue;
        }
        if current == '"' {
            index += 1;
            let start = index;
            while index < chars.len() && chars[index] != '"' {
                index += 1;
            }
            if index >= chars.len() {
                return Err(format!("unterminated string literal starting at position {tok_start}"));
            }
            out.push((Token::String(chars[start..index].iter().collect()), tok_start));
            index += 1;
            continue;
        }
        if current.is_ascii_digit()
            || current == '.'
            || (current == '-'
                && index + 1 < chars.len()
                && (chars[index + 1].is_ascii_digit() || chars[index + 1] == '.')
                && prev_allows_unary(out.last().map(|(token, _)| token)))
        {
            let start = index;
            index += 1;
            while index < chars.len() && (chars[index].is_ascii_digit() || chars[index] == '.') {
                index += 1;
            }
            let raw = chars[start..index].iter().collect::<String>();
            let number = raw
                .parse::<f64>()
                .map_err(|_| format!("invalid number `{raw}` at position {tok_start}"))?;
            out.push((Token::Number(number), tok_start));
            continue;
        }

        let two = if index + 1 < chars.len() {
            Some(format!("{}{}", chars[index], chars[index + 1]))
        } else {
            None
        };
        if let Some(pair) = two.as_deref() {
            let op = match pair {
                "&&" => Some("&&"),
                "||" => Some("||"),
                "==" => Some("=="),
                "!=" => Some("!="),
                ">=" => Some(">="),
                "<=" => Some("<="),
                "??" => Some("??"),
                _ => None,
            };
            if let Some(op) = op {
                out.push((Token::Op(op), tok_start));
                index += 2;
                continue;
            }
        }

        let one = match current {
            '+' => Some("+"),
            '-' => Some("-"),
            '*' => Some("*"),
            '/' => Some("/"),
            '>' => Some(">"),
            '<' => Some("<"),
            '!' => Some("!"),
            _ => None,
        };
        if let Some(op) = one {
            out.push((Token::Op(op), tok_start));
            index += 1;
            continue;
        }

        if current.is_ascii_alphanumeric() || current == '_' || current == '$' {
            let start = index;
            index += 1;
            while index < chars.len() {
                let next = chars[index];
                if next.is_ascii_alphanumeric() || next == '_' || next == '$' || next == '.' {
                    index += 1;
                } else {
                    break;
                }
            }
            let word: String = chars[start..index].iter().collect();
            // Lowercase word aliases normalize to the symbolic operators so a
            // single AST/precedence applies (`not`/`!` > comparison > `and`/`&&` > `or`/`||`).
            let token = match word.as_str() {
                "and" => Token::Op("&&"),
                "or" => Token::Op("||"),
                "not" => Token::Op("!"),
                _ => Token::Ident(word),
            };
            out.push((token, tok_start));
            continue;
        }

        return Err(format!("unexpected token `{current}` at position {tok_start}"));
    }
    Ok(out)
}

/// A `-` starts a negative literal / unary minus only where an operand is
/// expected; after an operand it is binary subtraction (`close-1`).
fn prev_allows_unary(prev: Option<&Token>) -> bool {
    matches!(
        prev,
        None | Some(Token::LParen | Token::LBracket | Token::Comma | Token::Op(_))
    )
}

struct Parser {
    tokens: Vec<Token>,
    spans: Vec<usize>,
    index: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ObservedSeriesDependencies {
    pub(crate) price_offsets: BTreeSet<usize>,
    pub(crate) indicator_offsets: HashMap<String, BTreeSet<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StaticUsize {
    Value(usize),
    Invalid,
    Dynamic,
}

fn is_static_value_expression(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) => true,
        Expr::Symbol(name) => {
            name.starts_with('$') || matches!(name.as_str(), "true" | "false" | "null")
        }
        Expr::Unary { expr, .. } => is_static_value_expression(expr),
        Expr::Binary { left, right, .. } => {
            is_static_value_expression(left) && is_static_value_expression(right)
        }
        Expr::Call { name, args } => {
            matches!(name.as_str(), "max" | "min" | "abs" | "round" | "floor" | "ceil" | "sqrt")
                && args.iter().all(is_static_value_expression)
        }
        Expr::Indexed { .. } => false,
    }
}

/// Resolve constant offsets with the same evaluator used at runtime. Keeping
/// the arithmetic here in a second interpreter was rejected because even a
/// small difference in coercion, division or rounding changes which candle is
/// protected by the receipt gate.
fn static_usize(expr: &Expr, params: &BTreeMap<String, Value>) -> StaticUsize {
    if !is_static_value_expression(expr) {
        return StaticUsize::Dynamic;
    }
    let candles = [];
    let state = BTreeMap::new();
    let indicator_series = HashMap::new();
    let fundamentals = BTreeMap::new();
    let ctx = ExpressionContext {
        candles: &candles,
        state: &state,
        params,
        indicator_series: &indicator_series,
        fundamentals: &fundamentals,
        cursor: 0,
    };
    match eval_expr(expr, &ctx).ok().as_ref().and_then(usize_value) {
        Some(value) => StaticUsize::Value(value),
        None => StaticUsize::Invalid,
    }
}

fn static_window_size(expr: &Expr, params: &BTreeMap<String, Value>) -> Option<usize> {
    match static_usize(expr, params) {
        StaticUsize::Value(value) => Some(value),
        StaticUsize::Invalid => Some(0),
        StaticUsize::Dynamic => None,
    }
}

fn record_observed_dependency(
    name: &str,
    offset: usize,
    indicator_aliases: &HashSet<String>,
    out: &mut ObservedSeriesDependencies,
) {
    if is_price_field(name) {
        out.price_offsets.insert(offset);
    } else if indicator_aliases.contains(name) {
        out.indicator_offsets
            .entry(name.to_string())
            .or_default()
            .insert(offset);
    }
}

fn collect_observed_dependencies(
    expr: &Expr,
    cursor_offset: usize,
    params: &BTreeMap<String, Value>,
    indicator_aliases: &HashSet<String>,
    max_history: usize,
    out: &mut ObservedSeriesDependencies,
) {
    match expr {
        Expr::Literal(_) => {}
        Expr::Symbol(name) => {
            record_observed_dependency(name, cursor_offset, indicator_aliases, out)
        }
        Expr::Indexed { base, index } => {
            collect_observed_dependencies(
                index,
                cursor_offset,
                params,
                indicator_aliases,
                max_history,
                out,
            );
            match static_usize(index, params) {
                StaticUsize::Value(offset) => {
                    record_observed_dependency(
                        base,
                        cursor_offset.saturating_add(offset),
                        indicator_aliases,
                        out,
                    );
                }
                StaticUsize::Invalid => {}
                StaticUsize::Dynamic => {
                    for offset in cursor_offset..max_history {
                        record_observed_dependency(base, offset, indicator_aliases, out);
                    }
                }
            }
        }
        Expr::Unary { expr, .. } => collect_observed_dependencies(
            expr,
            cursor_offset,
            params,
            indicator_aliases,
            max_history,
            out,
        ),
        Expr::Binary { left, right, .. } => {
            collect_observed_dependencies(
                left,
                cursor_offset,
                params,
                indicator_aliases,
                max_history,
                out,
            );
            collect_observed_dependencies(
                right,
                cursor_offset,
                params,
                indicator_aliases,
                max_history,
                out,
            );
        }
        Expr::Call { name, args } => match (name.as_str(), args.as_slice()) {
            ("highest" | "lowest" | "slope" | "rising" | "falling", [value, window]) => {
                collect_observed_dependencies(
                    window,
                    cursor_offset,
                    params,
                    indicator_aliases,
                    max_history,
                    out,
                );
                let count = static_window_size(window, params).unwrap_or(max_history);
                for shift in 0..count.min(max_history) {
                    collect_observed_dependencies(
                        value,
                        cursor_offset.saturating_add(shift),
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
            ("all_true" | "any_true", [value, window]) => {
                collect_observed_dependencies(
                    window,
                    cursor_offset,
                    params,
                    indicator_aliases,
                    max_history,
                    out,
                );
                let count = static_window_size(window, params).unwrap_or(max_history);
                for shift in 0..count.min(max_history) {
                    collect_observed_dependencies(
                        value,
                        cursor_offset.saturating_add(shift),
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
            ("bars_since", [value]) => {
                for shift in 0..max_history {
                    collect_observed_dependencies(
                        value,
                        cursor_offset.saturating_add(shift),
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
            ("pivot_high" | "pivot_low", [value, span]) => {
                collect_observed_dependencies(
                    span,
                    cursor_offset,
                    params,
                    indicator_aliases,
                    max_history,
                    out,
                );
                let span = static_window_size(span, params).unwrap_or(max_history);
                for shift in 0..=span.saturating_mul(2).min(max_history.saturating_sub(1)) {
                    collect_observed_dependencies(
                        value,
                        cursor_offset.saturating_add(shift),
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
            ("pivot_high" | "pivot_low", [value, left, right]) => {
                collect_observed_dependencies(
                    left,
                    cursor_offset,
                    params,
                    indicator_aliases,
                    max_history,
                    out,
                );
                collect_observed_dependencies(
                    right,
                    cursor_offset,
                    params,
                    indicator_aliases,
                    max_history,
                    out,
                );
                let width = static_window_size(left, params)
                    .zip(static_window_size(right, params))
                    .map(|(left, right)| left.saturating_add(right))
                    .unwrap_or(max_history);
                for shift in 0..=width.min(max_history.saturating_sub(1)) {
                    collect_observed_dependencies(
                        value,
                        cursor_offset.saturating_add(shift),
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
            _ => {
                for arg in args {
                    collect_observed_dependencies(
                        arg,
                        cursor_offset,
                        params,
                        indicator_aliases,
                        max_history,
                        out,
                    );
                }
            }
        },
    }
}

/// Parse the same expression AST used by evaluation and return the candle or
/// indicator offsets that it can read. Offsets are relative to the expression
/// cursor (the latest visible base candle in the interpreter).
pub(crate) fn observed_series_dependencies(
    input: &str,
    params: &BTreeMap<String, Value>,
    indicator_aliases: &HashSet<String>,
    max_history: usize,
) -> Result<ObservedSeriesDependencies, String> {
    let expr = Parser::from_input(input)?.parse_complete()?;
    let mut out = ObservedSeriesDependencies::default();
    collect_observed_dependencies(&expr, 0, params, indicator_aliases, max_history, &mut out);
    Ok(out)
}

impl Parser {
    fn from_input(input: &str) -> Result<Self, String> {
        let spanned = tokenize_spanned(input)?;
        let (tokens, spans) = spanned.into_iter().unzip();
        Ok(Self { tokens, spans, index: 0 })
    }

    /// Describe the token at `index` (or end of input) with its position.
    fn describe(&self, index: usize) -> String {
        match self.tokens.get(index) {
            Some(token) => format!("{} at position {}", describe_token(token), self.spans[index]),
            None => "end of expression".to_string(),
        }
    }

    /// Parse a whole expression; any leftover token is an error, never ignored.
    fn parse_complete(&mut self) -> Result<Expr, String> {
        let expr = self.parse()?;
        if self.index < self.tokens.len() {
            return Err(format!("unexpected trailing {}", self.describe(self.index)));
        }
        Ok(expr)
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.index)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.index).cloned();
        if token.is_some() {
            self.index += 1;
        }
        token
    }

    fn parse(&mut self) -> Result<Expr, String> {
        self.parse_or()
    }

    fn parse_left_assoc(
        &mut self,
        operand: fn(&mut Self) -> Result<Expr, String>,
        operators: &[&'static str],
    ) -> Result<Expr, String> {
        let mut expr = operand(self)?;
        while let Some(op) = self.peek_binary_op(operators) {
            self.next();
            let right = operand(self)?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn peek_binary_op(&self, operators: &[&'static str]) -> Option<&'static str> {
        let Some(Token::Op(current)) = self.peek() else {
            return None;
        };
        operators
            .iter()
            .copied()
            .find(|candidate| *candidate == *current)
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_and, &["||"])
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_coalesce, &["&&"])
    }

    fn parse_coalesce(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_equality, &["??"])
    }

    fn parse_equality(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_comparison, &["==", "!="])
    }

    fn parse_comparison(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_term, &[">", "<", ">=", "<="])
    }

    fn parse_term(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_factor, &["+", "-"])
    }

    fn parse_factor(&mut self) -> Result<Expr, String> {
        self.parse_left_assoc(Self::parse_unary, &["*", "/"])
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        let op = match self.peek() {
            Some(Token::Op("!")) => Some("!"),
            Some(Token::Op("-")) => Some("-"),
            _ => None,
        };
        if let Some(op) = op {
            self.next();
            return Ok(Expr::Unary {
                op,
                expr: Box::new(self.parse_unary()?),
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let at = self.index;
        match self.next() {
            Some(Token::Number(value)) => Ok(Expr::Literal(Value::from(value))),
            Some(Token::String(value)) => Ok(Expr::Literal(Value::String(value))),
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            args.push(self.parse()?);
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.next();
                                continue;
                            }
                            break;
                        }
                    }
                    let close_at = self.index;
                    match self.next() {
                        Some(Token::RParen) => Ok(Expr::Call { name, args }),
                        _ => Err(format!("expected `)`, got {}", self.describe(close_at))),
                    }
                } else if matches!(self.peek(), Some(Token::LBracket)) {
                    self.next();
                    let index = self.parse()?;
                    let close_at = self.index;
                    match self.next() {
                        Some(Token::RBracket) => Ok(Expr::Indexed {
                            base: name,
                            index: Box::new(index),
                        }),
                        _ => Err(format!("expected `]`, got {}", self.describe(close_at))),
                    }
                } else {
                    Ok(Expr::Symbol(name))
                }
            }
            Some(Token::LParen) => {
                let expr = self.parse()?;
                let close_at = self.index;
                match self.next() {
                    Some(Token::RParen) => Ok(expr),
                    _ => Err(format!("expected `)`, got {}", self.describe(close_at))),
                }
            }
            _ => Err(format!("unexpected {}", self.describe(at))),
        }
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|value| value != 0.0).unwrap_or(false),
        Value::String(text) => !text.is_empty(),
        Value::Null => false,
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn number(value: &Value) -> Option<f64> {
    crate::util::value_as_f64(value)
}

fn usize_value(value: &Value) -> Option<usize> {
    number(value)
        .filter(|candidate| candidate.is_finite() && *candidate >= 0.0)
        .map(|candidate| candidate.round() as usize)
}

fn window_extreme(
    ctx: &ExpressionContext<'_>,
    expr: &Expr,
    window_expr: &Expr,
    want_high: bool,
) -> Result<Value, String> {
    let window = usize_value(&eval_expr(window_expr, ctx)?).unwrap_or(0);
    let values = ctx.numeric_window(expr, window)?;
    let Some(mut extreme) = values.first().copied() else {
        return Ok(Value::Null);
    };
    for value in values.into_iter().skip(1) {
        extreme = if want_high {
            extreme.max(value)
        } else {
            extreme.min(value)
        };
    }
    Ok(Value::from(extreme))
}

/// Upper bound of the `all_true`/`any_true` window.
pub(crate) const QUANTIFIER_MAX_WINDOW: f64 = 2000.0;

/// Validated bar count of `all_true(expr, n)` / `any_true(expr, n)`.
pub(crate) fn quantifier_window(value: &Value, name: &str) -> Result<usize, String> {
    match number(value) {
        Some(n) if n.is_finite() && n >= 1.0 && n.fract() == 0.0 && n <= QUANTIFIER_MAX_WINDOW => {
            Ok(n as usize)
        }
        _ => Err(format!(
            "수식 오류: {name}의 봉 수는 1 이상 {}이하의 정수여야 함",
            QUANTIFIER_MAX_WINDOW as u32
        )),
    }
}

/// Evaluates `expr` on each of the last `n` bars (current bar first). Every bar
/// is evaluated (no short-circuit) so an error in any bar is propagated, never
/// swallowed. When fewer than `n` bars exist the window cannot be satisfied and
/// the result is false for both quantifiers (matches `c1_checked`, which treats
/// that case as insufficient history).
fn quantify_window(
    ctx: &ExpressionContext<'_>,
    expr: &Expr,
    window_expr: &Expr,
    all: bool,
) -> Result<Value, String> {
    let name = if all { "all_true" } else { "any_true" };
    let n = quantifier_window(&eval_expr(window_expr, ctx)?, name)?;
    let Some(current) = ctx.current_index() else {
        return Ok(Value::Bool(false));
    };
    if current + 1 < n {
        return Ok(Value::Bool(false));
    }
    let mut all_hit = true;
    let mut any_hit = false;
    for k in 0..n {
        let hit = truthy(&eval_expr(expr, &ctx.with_cursor(current - k))?);
        all_hit &= hit;
        any_hit |= hit;
    }
    Ok(Value::Bool(if all { all_hit } else { any_hit }))
}

fn trend_slope(
    ctx: &ExpressionContext<'_>,
    expr: &Expr,
    window_expr: &Expr,
) -> Result<Value, String> {
    let window = usize_value(&eval_expr(window_expr, ctx)?).unwrap_or(0);
    if window < 2 {
        return Ok(Value::Null);
    }
    let values = ctx.numeric_window(expr, window)?;
    if values.len() < 2 {
        return Ok(Value::Null);
    }
    let newest = values[0];
    let oldest = *values.last().unwrap_or(&newest);
    let span = (values.len() - 1) as f64;
    if span <= 0.0 {
        return Ok(Value::Null);
    }
    Ok(Value::from((newest - oldest) / span))
}

fn monotonic_trend(
    ctx: &ExpressionContext<'_>,
    expr: &Expr,
    window_expr: &Expr,
    want_rising: bool,
) -> Result<Value, String> {
    let window = usize_value(&eval_expr(window_expr, ctx)?).unwrap_or(0);
    if window < 2 {
        return Ok(Value::Bool(false));
    }
    let values = ctx.numeric_window(expr, window)?;
    if values.len() < window {
        return Ok(Value::Bool(false));
    }
    let ok = values.windows(2).all(|pair| {
        if want_rising {
            pair[0] > pair[1]
        } else {
            pair[0] < pair[1]
        }
    });
    Ok(Value::Bool(ok))
}

fn bars_since(ctx: &ExpressionContext<'_>, expr: &Expr) -> Result<Value, String> {
    let Some(current) = ctx.current_index() else {
        return Ok(Value::Null);
    };
    for offset in 0..=current {
        if truthy(&ctx.eval_at_offset(expr, offset)?) {
            return Ok(Value::from(offset as u64));
        }
    }
    Ok(Value::Null)
}

fn pivot_value(
    ctx: &ExpressionContext<'_>,
    expr: &Expr,
    left_expr: &Expr,
    right_expr: &Expr,
    want_high: bool,
) -> Result<Value, String> {
    let left = usize_value(&eval_expr(left_expr, ctx)?).unwrap_or(0);
    let right = usize_value(&eval_expr(right_expr, ctx)?).unwrap_or(0);
    if left + right == 0 {
        return Ok(Value::Null);
    }

    let Some(current) = ctx.current_index() else {
        return Ok(Value::Null);
    };
    if right > current || left > current.saturating_sub(right) {
        return Ok(Value::Null);
    }

    let Some(pivot) = number(&ctx.eval_at_offset(expr, right)?).filter(|value| value.is_finite())
    else {
        return Ok(Value::Null);
    };
    for offset in 0..=(left + right) {
        if offset == right {
            continue;
        }
        let Some(candidate) =
            number(&ctx.eval_at_offset(expr, offset)?).filter(|value| value.is_finite())
        else {
            return Ok(Value::Null);
        };
        let broken = if want_high {
            pivot <= candidate
        } else {
            pivot >= candidate
        };
        if broken {
            return Ok(Value::Null);
        }
    }
    Ok(Value::from(pivot))
}

/// Resolve a fundamental `field` to a value (테마 E §1.5 Layer1). Directly-reported
/// ratios win; `per`/`pbr`/`earnings_yield` derive from the current `close` +
/// per-share figures so the valuation ratio reflects the live price, not a stale
/// vendor value. Shared by the expression path (`fund.*`) and the operand-condition
/// path so a form-built value screen and an expression screen behave identically.
/// Returns `None` when the field is unavailable.
pub(crate) fn fundamental_value(
    field: &str,
    fundamentals: &BTreeMap<String, f64>,
    close: Option<f64>,
) -> Option<f64> {
    if let Some(value) = fundamentals.get(field) {
        return Some(*value);
    }
    let close = close.filter(|c| c.is_finite() && *c > 0.0);
    let get = |key: &str| fundamentals.get(key).copied().filter(|v| v.is_finite());
    match field {
        "per" => match (close, get("eps")) {
            (Some(c), Some(eps)) if eps > 0.0 => Some(c / eps),
            _ => None,
        },
        "pbr" => match (close, get("bps")) {
            (Some(c), Some(bps)) if bps > 0.0 => Some(c / bps),
            _ => None,
        },
        "earnings_yield" => match (close, get("eps")) {
            (Some(c), Some(eps)) if c > 0.0 => Some((eps / c) * 100.0),
            _ => None,
        },
        // 테마 E §1.5 Layer 3 — valuation / margin of safety (derived).
        // Graham number: a conservative intrinsic-value proxy √(22.5·EPS·BPS).
        "graham_number" => match (get("eps"), get("bps")) {
            (Some(eps), Some(bps)) if eps > 0.0 && bps > 0.0 => Some((22.5 * eps * bps).sqrt()),
            _ => None,
        },
        // Margin of safety vs the Graham number, as a % (positive = undervalued).
        "margin_of_safety" => {
            match (
                close,
                fundamental_value("graham_number", fundamentals, close),
            ) {
                (Some(c), Some(g)) if g > 0.0 => Some(((g - c) / g) * 100.0),
                _ => None,
            }
        }
        // PEG = PER / EPS growth(%): lower is cheaper for the growth bought.
        "peg" => match (
            fundamental_value("per", fundamentals, close),
            get("eps_yoy"),
        ) {
            (Some(per), Some(growth)) if growth > 0.0 && per > 0.0 => Some(per / growth),
            _ => None,
        },
        _ => None,
    }
}

/// Today's intraday session aggregate for `field` over `candles_upto_current`.
pub(crate) fn session_field_value_with_state(
    candles_upto_current: &[Candle],
    field: &str,
    state: &BTreeMap<String, Value>,
) -> Option<f64> {
    let last = candles_upto_current.last()?;
    if !in_selected_us_session(last.ts, state) {
        return None;
    }
    let day = session_day_key(last.ts, state);
    let bars: Vec<Candle> = candles_upto_current
        .iter()
        .filter(|candle| session_day_key(candle.ts, state) == day && in_selected_us_session(candle.ts, state))
        .copied()
        .collect();
    let first = bars.first()?;
    let value = match field {
        "open" => first.open,
        "high" => bars.iter().map(|bar| bar.high).fold(f64::MIN, f64::max),
        "low" => bars.iter().map(|bar| bar.low).fold(f64::MAX, f64::min),
        "close" => bars.last().map(|bar| bar.close).unwrap_or(first.open),
        "volume" => bars.iter().map(|bar| bar.volume).sum(),
        // 당일 거래대금 ≈ Σ(종가×거래량). 봉에 거래대금 필드가 없어 근사.
        "value" | "turnover" => bars.iter().map(|bar| bar.close * bar.volume).sum(),
        "change_pct" => {
            let last_close = bars.last().map(|bar| bar.close).unwrap_or(first.open);
            if first.open.abs() < 1e-9 {
                return None;
            }
            (last_close / first.open - 1.0) * 100.0
        }
        _ => return None,
    };
    value.is_finite().then_some(value)
}

fn resolve_symbol(name: &str, ctx: &ExpressionContext<'_>) -> Value {
    match name {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" => Value::Null,
        "weekday" if !ctx.indicator_series.contains_key("weekday") => ctx.weekday_value(),
        _ if is_price_field(name) => ctx
            .price_at(name, 0)
            .map(Value::from)
            .unwrap_or(Value::Null),
        _ if name.starts_with("$params.") => ctx
            .params
            .get(name.trim_start_matches("$params."))
            .cloned()
            .unwrap_or(Value::Null),
        _ if name.starts_with('$') => ctx
            .params
            .get(name.trim_start_matches('$'))
            .cloned()
            .unwrap_or(Value::Null),
        _ if name.starts_with("state.") => ctx
            .state
            .get(name.trim_start_matches("state."))
            .cloned()
            .unwrap_or(Value::Null),
        _ if name.starts_with("position.") => {
            ctx.resolve_position(name.trim_start_matches("position."))
        }
        _ if name.starts_with("event.") => ctx.state.get(name).cloned().unwrap_or(Value::Null),
        _ if name.starts_with("session.") => {
            ctx.resolve_session(name.trim_start_matches("session."))
        }
        _ if name.starts_with("fund.") => ctx.resolve_fundamental(name.trim_start_matches("fund.")),
        _ => ctx
            .indicator_at(name, 0)
            .map(Value::from)
            .unwrap_or(Value::Null),
    }
}

/// Resolve `base[offset]`. Only price fields and indicators carry a bar series;
/// anything else (state/params) is not indexable and resolves to null.
fn resolve_indexed(base: &str, offset: usize, ctx: &ExpressionContext<'_>) -> Value {
    if is_price_field(base) {
        return ctx
            .price_at(base, offset)
            .map(Value::from)
            .unwrap_or(Value::Null);
    }
    if base.starts_with('$') || base.starts_with("state.") || base.starts_with("position.") {
        return Value::Null;
    }
    ctx.indicator_at(base, offset)
        .map(Value::from)
        .unwrap_or(Value::Null)
}

fn eval_expr(expr: &Expr, ctx: &ExpressionContext<'_>) -> Result<Value, String> {
    match expr {
        Expr::Literal(value) => Ok(value.clone()),
        Expr::Symbol(name) => Ok(resolve_symbol(name, ctx)),
        Expr::Indexed { base, index } => {
            let raw = number(&eval_expr(index, ctx)?).unwrap_or(f64::NAN);
            if !raw.is_finite() || raw < 0.0 {
                return Ok(Value::Null);
            }
            Ok(resolve_indexed(base, raw.round() as usize, ctx))
        }
        Expr::Unary { op, expr } => {
            let value = eval_expr(expr, ctx)?;
            match *op {
                "!" => Ok(Value::Bool(!truthy(&value))),
                "-" => Ok(Value::from(-number(&value).unwrap_or_default())),
                _ => Err(format!("unsupported unary operator: {op}")),
            }
        }
        Expr::Binary { left, op, right } => {
            let left_value = eval_expr(left, ctx)?;
            if *op == "??" && !left_value.is_null() {
                return Ok(left_value);
            }
            if *op == "&&" && !truthy(&left_value) {
                return Ok(Value::Bool(false));
            }
            if *op == "||" && truthy(&left_value) {
                return Ok(Value::Bool(true));
            }
            let right_value = eval_expr(right, ctx)?;
            match *op {
                "??" => Ok(right_value),
                "&&" => Ok(Value::Bool(truthy(&left_value) && truthy(&right_value))),
                "||" => Ok(Value::Bool(truthy(&left_value) || truthy(&right_value))),
                "==" => Ok(Value::Bool(match (&left_value, &right_value) {
                    (Value::Null, _) | (_, Value::Null) => false,
                    (Value::String(left_text), Value::String(right_text)) => left_text == right_text,
                    _ => number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| (left - right).abs() < 1e-9)
                        .unwrap_or_else(|| left_value == right_value),
                })),
                "!=" => Ok(Value::Bool(match (&left_value, &right_value) {
                    (Value::Null, _) | (_, Value::Null) => false,
                    (Value::String(left_text), Value::String(right_text)) => left_text != right_text,
                    _ => number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| (left - right).abs() >= 1e-9)
                        .unwrap_or_else(|| left_value != right_value),
                })),
                ">" => Ok(Value::Bool(
                    number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| left > right)
                        .unwrap_or(false),
                )),
                "<" => Ok(Value::Bool(
                    number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| left < right)
                        .unwrap_or(false),
                )),
                ">=" => Ok(Value::Bool(
                    number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| left >= right)
                        .unwrap_or(false),
                )),
                "<=" => Ok(Value::Bool(
                    number(&left_value)
                        .zip(number(&right_value))
                        .map(|(left, right)| left <= right)
                        .unwrap_or(false),
                )),
                "+" => Ok(Value::from(
                    number(&left_value).unwrap_or_default() + number(&right_value).unwrap_or_default(),
                )),
                "-" => Ok(Value::from(
                    number(&left_value).unwrap_or_default() - number(&right_value).unwrap_or_default(),
                )),
                "*" => Ok(Value::from(
                    number(&left_value).unwrap_or_default() * number(&right_value).unwrap_or_default(),
                )),
                "/" => {
                    let divisor = number(&right_value).unwrap_or_default();
                    if divisor.abs() < 1e-9 {
                        return Ok(Value::Null);
                    }
                    Ok(Value::from(number(&left_value).unwrap_or_default() / divisor))
                }
                _ => Err(format!("unsupported binary operator: {op}")),
            }
        }
        Expr::Call { name, args } => {
            match name.as_str() {
                "highest" => match args.as_slice() {
                    [expr, window] => window_extreme(ctx, expr, window, true),
                    _ => Err("highest(expr, window) expects 2 arguments".to_string()),
                },
                "lowest" => match args.as_slice() {
                    [expr, window] => window_extreme(ctx, expr, window, false),
                    _ => Err("lowest(expr, window) expects 2 arguments".to_string()),
                },
                "slope" => match args.as_slice() {
                    [expr, window] => trend_slope(ctx, expr, window),
                    _ => Err("slope(expr, window) expects 2 arguments".to_string()),
                },
                "rising" => match args.as_slice() {
                    [expr, window] => monotonic_trend(ctx, expr, window, true),
                    _ => Err("rising(expr, window) expects 2 arguments".to_string()),
                },
                "falling" => match args.as_slice() {
                    [expr, window] => monotonic_trend(ctx, expr, window, false),
                    _ => Err("falling(expr, window) expects 2 arguments".to_string()),
                },
                "bars_since" => match args.as_slice() {
                    [expr] => bars_since(ctx, expr),
                    _ => Err("bars_since(expr) expects 1 argument".to_string()),
                },
                "pivot_high" => match args.as_slice() {
                    [expr, span] => pivot_value(ctx, expr, span, span, true),
                    [expr, left, right] => pivot_value(ctx, expr, left, right, true),
                    _ => Err(
                        "pivot_high(expr, span) or pivot_high(expr, left, right) expects 2 or 3 arguments"
                            .to_string(),
                    ),
                },
                "pivot_low" => match args.as_slice() {
                    [expr, span] => pivot_value(ctx, expr, span, span, false),
                    [expr, left, right] => pivot_value(ctx, expr, left, right, false),
                    _ => Err(
                        "pivot_low(expr, span) or pivot_low(expr, left, right) expects 2 or 3 arguments"
                            .to_string(),
                    ),
                },
                "abs" | "round" | "floor" | "ceil" | "sqrt" => {
                    let [arg] = args.as_slice() else {
                        return Err(format!("수식 오류: {name}(값)에는 값 1개가 필요함"));
                    };
                    let value = eval_expr(arg, ctx)?;
                    let Some(x) = number(&value) else {
                        return Ok(Value::Null);
                    };
                    let result = match name.as_str() {
                        "abs" => x.abs(),
                        "round" => x.round(),
                        "floor" => x.floor(),
                        "ceil" => x.ceil(),
                        _ => {
                            if x < 0.0 {
                                return Err("수식 오류: sqrt는 음수에 쓸 수 없음".to_string());
                            }
                            x.sqrt()
                        }
                    };
                    if !result.is_finite() {
                        return Err(format!("수식 오류: {name} 결과가 유한하지 않음"));
                    }
                    Ok(Value::from(result))
                }
                "all_true" | "any_true" => match args.as_slice() {
                    [expr, window] => quantify_window(ctx, expr, window, name == "all_true"),
                    _ => Err(format!("수식 오류: {name}(식, 봉 수)에는 값 2개가 필요함")),
                },
                "weekday" => {
                    if !args.is_empty() {
                        return Err("수식 오류: weekday()에는 값이 필요 없음".to_string());
                    }
                    Ok(ctx.weekday_value())
                }
                "max" => {
                    let evaluated = args
                        .iter()
                        .map(|arg| eval_expr(arg, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut values = evaluated.iter().filter_map(number);
                    let Some(first) = values.next() else {
                        return Ok(Value::Null);
                    };
                    Ok(Value::from(values.fold(first, f64::max)))
                }
                "min" => {
                    let evaluated = args
                        .iter()
                        .map(|arg| eval_expr(arg, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut values = evaluated.iter().filter_map(number);
                    let Some(first) = values.next() else {
                        return Ok(Value::Null);
                    };
                    Ok(Value::from(values.fold(first, f64::min)))
                }
                "orb_high" => {
                    let evaluated = args
                        .iter()
                        .map(|arg| eval_expr(arg, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(ctx.opening_range(
                        evaluated.first().and_then(number).unwrap_or(f64::NAN),
                        true,
                    ))
                }
                "orb_low" => {
                    let evaluated = args
                        .iter()
                        .map(|arg| eval_expr(arg, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(ctx.opening_range(
                        evaluated.first().and_then(number).unwrap_or(f64::NAN),
                        false,
                    ))
                }
                _ => Err(format!("unsupported function: {name}")),
            }
        }
    }
}

/// Validate that `raw` tokenizes and parses completely (no leftover tokens).
pub fn validate_expression(raw: &str) -> Result<(), String> {
    let expr = Parser::from_input(raw)?.parse_complete()?;
    validate_expr_symbols(&expr)
}

pub fn eval_to_value(input: &str, ctx: &ExpressionContext<'_>) -> Result<Value, String> {
    let expr = Parser::from_input(input)?.parse_complete()?;
    eval_expr(&expr, ctx)
}

/// Kleene view of an expression: a `null` result is unknown (`None`), anything else is truthy/falsy.
pub fn eval_to_tri(input: &str, ctx: &ExpressionContext<'_>) -> Result<Option<bool>, String> {
    let value = eval_to_value(input, ctx)?;
    Ok(if value.is_null() { None } else { Some(truthy(&value)) })
}

pub fn eval_to_bool(input: &str, ctx: &ExpressionContext<'_>) -> Result<bool, String> {
    Ok(truthy(&eval_to_value(input, ctx)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_context() -> ExpressionContext<'static> {
        let candles: &'static [Candle] =
            Box::leak(Box::new(vec![Candle::new(1, 10.0, 14.0, 9.0, 12.0, 100.0)]));
        let state = Box::leak(Box::new(BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("waiting_rebound".to_string()),
            ),
            ("last_exit_price".to_string(), Value::from(10.0)),
        ])));
        let params = Box::leak(Box::new(BTreeMap::from([(
            "rebound_pct".to_string(),
            Value::from(5.0),
        )])));
        let indicators = Box::leak(Box::new(HashMap::new()));
        ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals: Box::leak(Box::new(std::collections::BTreeMap::<String, f64>::new())),
            cursor: candles.len().saturating_sub(1),
        }
    }

    #[test]
    fn shared_is_price_field_covers_seven_canonical_fields() {
        for field in [
            "close", "open", "high", "low", "volume", "change", "price",
        ] {
            assert!(crate::graph_runtime::is_price_field(field), "{field}");
            assert!(
                crate::graph_runtime::is_price_field(&format!(" {field} ")),
                "{field}"
            );
        }
        assert!(!crate::graph_runtime::is_price_field("close_pct"));
        assert!(!crate::graph_runtime::is_price_field(""));
    }

    #[test]
    fn price_alias_and_change_use_canonical_candle_fields() {
        let ctx = sample_context(); // close 12, open 10
        assert_eq!(eval_to_value("price", &ctx).unwrap(), Value::from(12.0));
        assert_eq!(
            eval_to_value("price[0]", &ctx).unwrap(),
            Value::from(12.0)
        );
        assert_eq!(eval_to_value("change", &ctx).unwrap(), Value::from(2.0));
        assert_eq!(
            eval_to_value("change[0]", &ctx).unwrap(),
            Value::from(2.0)
        );
    }

    #[test]
    fn missing_indicator_alias_is_not_numeric_zero() {
        let ctx = sample_context();

        assert!(!eval_to_bool("ghost < 30", &ctx).unwrap());
        assert!(!eval_to_bool("ghost > 30", &ctx).unwrap());
        assert!(!eval_to_bool("ghost >= 0", &ctx).unwrap());
    }

    #[test]
    fn unset_state_comparisons_fail_closed() {
        let ctx = sample_context();

        assert!(!eval_to_bool("state.never_set < 1", &ctx).unwrap());
        assert!(!eval_to_bool("state.never_set == null", &ctx).unwrap());
        assert!(!eval_to_bool("state.never_set != 0", &ctx).unwrap());
    }

    #[test]
    fn finite_indicator_comparisons_are_unchanged() {
        let mut ctx = sample_context();
        ctx.indicator_series =
            Box::leak(Box::new(HashMap::from([("ema20".to_string(), vec![6.0])])));

        assert!(eval_to_bool("ema20 > 5", &ctx).unwrap());
        assert!(!eval_to_bool("ema20 < 5", &ctx).unwrap());
    }

    #[test]
    fn arithmetic_still_defaults_missing_values_to_zero() {
        let ctx = sample_context();

        assert!(eval_to_bool("state.never_set + 1 == 1", &ctx).unwrap());
    }

    fn bars_context(
        candles: &'static [Candle], state: BTreeMap<String, Value>,
    ) -> ExpressionContext<'static> {
        ExpressionContext {
            candles,
            state: Box::leak(Box::new(state)),
            params: Box::leak(Box::new(BTreeMap::new())),
            indicator_series: Box::leak(Box::new(HashMap::new())),
            fundamentals: Box::leak(Box::new(BTreeMap::<String, f64>::new())),
            cursor: candles.len() - 1,
        }
    }

    fn four_bars() -> &'static [Candle] {
        // open/close: (10,12) (12,11) (11,13) (13,16)
        Box::leak(Box::new(vec![
            Candle::new(1, 10.0, 12.0, 9.0, 12.0, 1.0),
            Candle::new(2, 12.0, 12.0, 9.0, 11.0, 1.0),
            Candle::new(3, 11.0, 14.0, 9.0, 13.0, 1.0),
            Candle::new(4, 13.0, 17.0, 9.0, 16.0, 1.0),
        ]))
    }

    #[test]
    fn math_functions_evaluate_and_reject_bad_input() {
        let ctx = sample_context(); // close 12 open 10
        assert!(eval_to_bool("abs(-3) == 3 && abs(close - 20) == 8", &ctx).unwrap());
        assert!(eval_to_bool("round(2.5) == 3 && round(-2.4) == -2", &ctx).unwrap());
        assert!(eval_to_bool("floor(2.9) == 2 && floor(-2.1) == -3", &ctx).unwrap());
        assert!(eval_to_bool("ceil(2.1) == 3 && ceil(-2.9) == -2", &ctx).unwrap());
        assert!(eval_to_bool("sqrt(16) == 4 && sqrt(0) == 0", &ctx).unwrap());
        assert!(eval_to_value("sqrt(-1)", &ctx).unwrap_err().contains("sqrt"));
        assert!(eval_to_value("sqrt(close - 20)", &ctx).is_err());
        for bad in ["abs()", "abs(1, 2)", "sqrt(1, 2)", "round()"] {
            assert!(eval_to_value(bad, &ctx).unwrap_err().contains("값 1개"), "{bad}");
        }
        assert!(eval_to_value("abs(null)", &ctx).unwrap().is_null());
    }

    #[test]
    fn all_true_any_true_window_semantics() {
        let ctx = bars_context(four_bars(), BTreeMap::new());
        assert!(eval_to_bool("all_true(close > 10, 4)", &ctx).unwrap());
        assert!(!eval_to_bool("all_true(close > open, 3)", &ctx).unwrap()); // bar 2: 11 < 12
        assert!(eval_to_bool("all_true(close > open, 1)", &ctx).unwrap());
        assert!(eval_to_bool("any_true(close < open, 4)", &ctx).unwrap());
        assert!(!eval_to_bool("any_true(close < open, 1)", &ctx).unwrap());
        assert!(eval_to_bool("any_true(close > 15, 3)", &ctx).unwrap());
        assert!(!eval_to_bool("any_true(close > 100, 3)", &ctx).unwrap());
        // fewer bars than n: window cannot be satisfied for either quantifier
        assert!(!eval_to_bool("all_true(close > 0, 5)", &ctx).unwrap());
        assert!(!eval_to_bool("any_true(close > 0, 5)", &ctx).unwrap());
    }

    #[test]
    fn quantifier_rejects_bad_window_and_propagates_inner_errors() {
        let ctx = bars_context(four_bars(), BTreeMap::new());
        for n in ["0", "-1", "1.5", "\"x\"", "null", "2001", "close / 0"] {
            for f in ["all_true", "any_true"] {
                let input = format!("{f}(close > 0, {n})");
                assert!(eval_to_value(&input, &ctx).is_err(), "{input}");
            }
        }
        assert!(eval_to_value("all_true(close > 0)", &ctx).unwrap_err().contains("값 2개"));
        // an error in any bar is never read as false, even after a decisive bar
        assert!(eval_to_value("all_true(no_such_fn(1), 3)", &ctx).is_err());
        assert!(eval_to_value("any_true(no_such_fn(1), 3)", &ctx).is_err());
        assert!(eval_to_value("any_true(close > 0 || no_such_fn(1), 3)", &ctx).unwrap().as_bool() == Some(true));
        assert!(eval_to_value("any_true(close > 0 || no_such_fn(1) , 3) && sqrt(-1) > 0", &ctx).is_err());
    }

    #[test]
    fn quantifier_dependencies_cover_window_offsets() {
        let aliases = HashSet::from(["rsi".to_string()]);
        let params = BTreeMap::new();
        for f in ["all_true", "any_true"] {
            let deps =
                observed_series_dependencies(&format!("{f}(close > rsi, 5)"), &params, &aliases, 100)
                    .unwrap();
            assert_eq!(deps.price_offsets.iter().copied().collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
            assert_eq!(
                deps.indicator_offsets["rsi"].iter().copied().collect::<Vec<_>>(),
                vec![0, 1, 2, 3, 4]
            );
        }
        let nested = observed_series_dependencies("all_true(close[2] > 0, 3)", &params, &aliases, 100).unwrap();
        assert_eq!(nested.price_offsets.iter().copied().collect::<Vec<_>>(), vec![2, 3, 4]);
    }

    fn state_of(zone: &str, session: &str, daily: bool) -> BTreeMap<String, Value> {
        let mut state = BTreeMap::from([
            ("__n2_session_timezone".to_string(), Value::from(zone)),
            ("__n2_market_session".to_string(), Value::from(session)),
        ]);
        if daily {
            state.insert("__historical_date_bars".to_string(), Value::Bool(true));
        }
        state
    }

    fn weekday_at(ts: i64, state: BTreeMap<String, Value>) -> f64 {
        let candles: &'static [Candle] =
            Box::leak(Box::new(vec![Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0)]));
        let ctx = bars_context(candles, state);
        let call = number(&eval_to_value("weekday()", &ctx).unwrap()).unwrap();
        let alias = number(&eval_to_value("weekday", &ctx).unwrap()).unwrap();
        assert_eq!(call, alias);
        call
    }

    #[test]
    fn weekday_uses_trading_date_not_utc_or_host_zone() {
        use chrono::TimeZone;
        let utc = |y, m, d, h, mi| chrono::Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap().timestamp();
        // KST: 2026-12-14 (Mon) 00:30 KST == Sun 15:30 UTC
        assert_eq!(weekday_at(utc(2026, 12, 13, 15, 30), BTreeMap::new()), 1.0);
        assert_eq!(weekday_at(utc(2026, 12, 13, 15, 30), state_of("Asia/Seoul", "J", false)), 1.0);
        // ET regular: Fri 2026-12-11 16:00 ET (21:00 UTC) stays Friday
        assert_eq!(weekday_at(utc(2026, 12, 11, 21, 0), state_of("America/New_York", "regular", false)), 5.0);
        // ET regular: Mon 2026-12-14 20:30 ET is already Tue UTC but stays Monday
        assert_eq!(weekday_at(utc(2026, 12, 15, 1, 30), state_of("America/New_York", "regular", false)), 1.0);
        // ET daytime: Sun 2026-12-13 20:30 ET -> trading date Monday
        assert_eq!(weekday_at(utc(2026, 12, 14, 1, 30), state_of("America/New_York", "daytime", false)), 1.0);
        // ET daytime: Sun 19:30 ET is still Sunday
        assert_eq!(weekday_at(utc(2026, 12, 14, 0, 30), state_of("America/New_York", "daytime", false)), 7.0);
        // ET daytime: Fri 20:30 ET -> Saturday
        assert_eq!(weekday_at(utc(2026, 12, 12, 1, 30), state_of("America/New_York", "daytime", false)), 6.0);
        // DST (EDT, UTC-4): Mon 2026-07-06 20:30 ET daytime -> Tue
        assert_eq!(weekday_at(utc(2026, 7, 7, 0, 30), state_of("America/New_York", "daytime", false)), 2.0);
        // DST shift day: Sun 2026-03-08 20:30 EDT (00:30 UTC Mar 9) daytime -> Monday
        assert_eq!(weekday_at(utc(2026, 3, 9, 0, 30), state_of("America/New_York", "daytime", false)), 1.0);
        // daily bars keep their stored UTC date regardless of zone
        assert_eq!(weekday_at(utc(2026, 12, 11, 0, 0), state_of("Asia/Seoul", "J", true)), 5.0);
        // shared source: day key and weekday agree
        let state = state_of("America/New_York", "daytime", false);
        assert_eq!(session_day_key(utc(2026, 12, 14, 1, 30), &state), "2026-12-14");
        assert!(eval_to_value("weekday(1)", &bars_context(four_bars(), BTreeMap::new())).is_err());
    }


    #[test]
    fn evaluates_bar_offset_indexing_for_price_and_indicator() {
        // Three bars; closes 10, 11, 12. ema20 series 5, 6, 7.
        let candles: &'static [Candle] = Box::leak(Box::new(vec![
            Candle::new(1, 10.0, 10.0, 9.5, 10.0, 100.0),
            Candle::new(2, 10.5, 11.5, 10.0, 11.0, 100.0),
            Candle::new(3, 11.0, 13.0, 10.5, 12.0, 100.0),
        ]));
        let state = Box::leak(Box::new(BTreeMap::new()));
        let params = Box::leak(Box::new(BTreeMap::new()));
        let indicators = Box::leak(Box::new(HashMap::from([(
            "ema20".to_string(),
            vec![5.0, 6.0, 7.0],
        )])));
        let ctx = ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals: Box::leak(Box::new(std::collections::BTreeMap::<String, f64>::new())),
            cursor: candles.len().saturating_sub(1),
        };

        // close[0] = 12 (current), close[1] = 11 (previous), high[2] = 10.
        assert_eq!(
            eval_to_value("close[0]", &ctx).unwrap().as_f64(),
            Some(12.0)
        );
        assert_eq!(
            eval_to_value("close[1]", &ctx).unwrap().as_f64(),
            Some(11.0)
        );
        assert_eq!(eval_to_value("high[2]", &ctx).unwrap().as_f64(), Some(10.0));
        // ema20[1] = 6 (previous bar's indicator value).
        assert_eq!(eval_to_value("ema20[1]", &ctx).unwrap().as_f64(), Some(6.0));
        // "20이평 터치 후 직전봉 위": low[0] <= ema20[1] is false here (low 10.5 > 6).
        assert!(eval_to_bool("low[0] <= ema20[1] && close[0] > close[1]", &ctx).unwrap() == false);
        // Out-of-range offset resolves to null (not a panic).
        assert!(eval_to_value("close[9]", &ctx).unwrap().is_null());
    }

    #[test]
    fn evaluates_fundamental_sources_direct_and_close_derived() {
        // One bar, close 90,000. Fundamentals: eps 9,000 / bps 60,000 / roe 12.5%.
        let candles: &'static [Candle] = Box::leak(Box::new(vec![Candle::new(
            1, 90_000.0, 91_000.0, 89_000.0, 90_000.0, 1_000.0,
        )]));
        let state = Box::leak(Box::new(BTreeMap::new()));
        let params = Box::leak(Box::new(BTreeMap::new()));
        let indicators = Box::leak(Box::new(HashMap::new()));
        let fundamentals = Box::leak(Box::new(BTreeMap::<String, f64>::from([
            ("eps".to_string(), 9_000.0),
            ("bps".to_string(), 60_000.0),
            ("roe".to_string(), 12.5),
            ("debt_to_equity".to_string(), 40.0),
        ])));
        let ctx = ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals,
            cursor: candles.len().saturating_sub(1),
        };

        // Direct fundamental.
        assert_eq!(
            eval_to_value("fund.roe", &ctx).unwrap().as_f64(),
            Some(12.5)
        );
        // PER derived from close/eps = 90,000 / 9,000 = 10.
        assert_eq!(
            eval_to_value("fund.per", &ctx).unwrap().as_f64(),
            Some(10.0)
        );
        // PBR derived from close/bps = 90,000 / 60,000 = 1.5.
        assert_eq!(eval_to_value("fund.pbr", &ctx).unwrap().as_f64(), Some(1.5));
        // Layer 3: Graham number √(22.5·9000·60000) ≈ 110,227; close 90,000 →
        // margin of safety ≈ +18.4% (undervalued).
        let graham = eval_to_value("fund.graham_number", &ctx)
            .unwrap()
            .as_f64()
            .unwrap();
        assert!((graham - 110_227.0).abs() < 2.0);
        let mos = eval_to_value("fund.margin_of_safety", &ctx)
            .unwrap()
            .as_f64()
            .unwrap();
        assert!((mos - 18.35).abs() < 0.2);
        assert!(eval_to_bool("fund.margin_of_safety > 15", &ctx).unwrap());
        // A Graham-style value+quality screen composes them.
        assert!(eval_to_bool("fund.per < 15 && fund.pbr < 2 && fund.roe > 10", &ctx).unwrap());
        assert!(!eval_to_bool("fund.per > 15", &ctx).unwrap());
        // Missing fundamentals resolve to null and numeric comparisons fail closed.
        assert!(eval_to_value("fund.psr", &ctx).unwrap().is_null());
        assert!(!eval_to_bool("fund.psr < 5", &ctx).unwrap());
        assert!(!eval_to_bool("fund.psr > 0 && fund.psr < 5", &ctx).unwrap());
    }

    #[test]
    fn evaluates_session_anchors_for_surge_detection() {
        // Day 1: one bar (open 100). Day 2 (86_400s later): three intraday bars that
        // open at 200 and run up — session anchors must reflect only day 2.
        let day2 = 86_400 + 9 * 3600; // a ts whose KST day is day index 1
        let candles: &'static [Candle] = Box::leak(Box::new(vec![
            Candle::new(0, 100.0, 105.0, 95.0, 100.0, 1000.0),
            Candle::new(day2, 200.0, 210.0, 198.0, 205.0, 5000.0),
            Candle::new(day2 + 600, 205.0, 230.0, 204.0, 220.0, 9000.0),
            Candle::new(day2 + 1200, 220.0, 240.0, 219.0, 236.0, 12000.0),
        ]));
        let state = Box::leak(Box::new(BTreeMap::new()));
        let params = Box::leak(Box::new(BTreeMap::new()));
        let indicators = Box::leak(Box::new(HashMap::new()));
        let ctx = ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals: Box::leak(Box::new(std::collections::BTreeMap::<String, f64>::new())),
            cursor: candles.len().saturating_sub(1),
        };

        assert_eq!(
            eval_to_value("session.open", &ctx).unwrap().as_f64(),
            Some(200.0)
        );
        assert_eq!(
            eval_to_value("session.high", &ctx).unwrap().as_f64(),
            Some(240.0)
        );
        assert_eq!(
            eval_to_value("session.low", &ctx).unwrap().as_f64(),
            Some(198.0)
        );
        // (236/200 - 1)*100 = 18% since today's open.
        let change = eval_to_value("session.change_pct", &ctx)
            .unwrap()
            .as_f64()
            .unwrap();
        assert!((change - 18.0).abs() < 1e-9);
        // Surge gate: up >5% from the open on heavy volume.
        assert!(eval_to_bool("session.change_pct > 5", &ctx).unwrap());

        // 급등주 탐색 보강: 당일 거래량/거래대금 + 현재가=당일고가.
        // volume = 5000+9000+12000 = 26000.
        assert_eq!(
            eval_to_value("session.volume", &ctx).unwrap().as_f64(),
            Some(26_000.0)
        );
        // value(거래대금) ≈ 205*5000 + 220*9000 + 236*12000 = 5,837,000.
        assert_eq!(
            eval_to_value("session.value", &ctx).unwrap().as_f64(),
            Some(5_837_000.0)
        );
        // 당일 거래대금 필터(예: > 5,000,000) 통과.
        assert!(eval_to_bool("session.value > 5000000", &ctx).unwrap());
        // 현재가 = 당일 고가? 마지막 종가 236 < 당일고가 240 → false(아직 고가 아님).
        assert!(!eval_to_bool("close >= session.high", &ctx).unwrap());

        // Opening-range over the first 11 minutes covers the first two day-2 bars
        // (at +0s and +600s); the +1200s bar is excluded. ORB high = 230, low = 198.
        assert_eq!(
            eval_to_value("orb_high(11)", &ctx).unwrap().as_f64(),
            Some(230.0)
        );
        assert_eq!(
            eval_to_value("orb_low(11)", &ctx).unwrap().as_f64(),
            Some(198.0)
        );
        // Breakout above the opening range high.
        assert!(eval_to_bool("close[0] > orb_high(11)", &ctx).unwrap());
    }

    #[test]
    fn evaluates_reentry_expression() {
        let ctx = sample_context();
        let ok = eval_to_bool(
            r#"state.position_state == "flat" || (state.position_state == "waiting_rebound" && close >= state.last_exit_price * (1 + $rebound_pct / 100))"#,
            &ctx,
        )
        .expect("expression evaluates");
        assert!(ok);
    }

    #[test]
    fn evaluates_write_expression_with_coalesce_and_max() {
        let mut ctx = sample_context();
        let mut state = ctx.state.clone();
        state.insert("highest_since_entry".to_string(), Value::Null);
        ctx.state = Box::leak(Box::new(state));
        let value =
            eval_to_value("max(state.highest_since_entry ?? high, high)", &ctx).expect("value");
        assert_eq!(value.as_f64(), Some(14.0));
    }

    #[test]
    fn evaluates_window_trend_and_bars_since_helpers() {
        let candles: &'static [Candle] = Box::leak(Box::new(vec![
            Candle::new(1, 10.0, 10.0, 8.0, 9.0, 1000.0),
            Candle::new(2, 10.0, 13.0, 9.0, 12.0, 900.0),
            Candle::new(3, 12.0, 14.0, 10.0, 13.0, 800.0),
            Candle::new(4, 13.0, 15.0, 11.0, 14.0, 700.0),
        ]));
        let state = Box::leak(Box::new(BTreeMap::new()));
        let params = Box::leak(Box::new(BTreeMap::new()));
        let indicators = Box::leak(Box::new(HashMap::from([
            ("ema20".to_string(), vec![8.0, 9.0, 10.0, 11.0]),
            ("ema60".to_string(), vec![7.0, 7.5, 8.0, 8.5]),
        ])));
        let ctx = ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals: Box::leak(Box::new(std::collections::BTreeMap::<String, f64>::new())),
            cursor: candles.len().saturating_sub(1),
        };

        assert_eq!(
            eval_to_value("highest(high, 3)", &ctx).unwrap().as_f64(),
            Some(15.0)
        );
        assert_eq!(
            eval_to_value("lowest(low, 3)", &ctx).unwrap().as_f64(),
            Some(9.0)
        );
        assert_eq!(
            eval_to_value("slope(ema20 - ema60, 3)", &ctx)
                .unwrap()
                .as_f64(),
            Some(0.5)
        );
        assert_eq!(eval_to_bool("rising(close, 4)", &ctx).unwrap(), true);
        assert_eq!(eval_to_bool("falling(volume, 4)", &ctx).unwrap(), true);
        assert_eq!(
            eval_to_value("bars_since(close < open)", &ctx)
                .unwrap()
                .as_u64(),
            Some(3)
        );
    }

    #[test]
    fn evaluates_pivot_helpers_for_price_and_indicator_series() {
        let candles: &'static [Candle] = Box::leak(Box::new(vec![
            Candle::new(1, 10.0, 10.0, 9.0, 10.0, 100.0),
            Candle::new(2, 11.0, 14.0, 6.0, 12.0, 100.0),
            Candle::new(3, 10.0, 9.0, 8.0, 9.0, 100.0),
        ]));
        let state = Box::leak(Box::new(BTreeMap::new()));
        let params = Box::leak(Box::new(BTreeMap::new()));
        let indicators = Box::leak(Box::new(HashMap::from([(
            "rsi14".to_string(),
            vec![40.0, 28.0, 35.0],
        )])));
        let ctx = ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicators,
            fundamentals: Box::leak(Box::new(std::collections::BTreeMap::<String, f64>::new())),
            cursor: candles.len().saturating_sub(1),
        };

        assert_eq!(
            eval_to_value("pivot_high(high, 1)", &ctx).unwrap().as_f64(),
            Some(14.0)
        );
        assert_eq!(
            eval_to_value("pivot_low(low, 1)", &ctx).unwrap().as_f64(),
            Some(6.0)
        );
        assert_eq!(
            eval_to_value("pivot_low(rsi14, 1, 1)", &ctx)
                .unwrap()
                .as_f64(),
            Some(28.0)
        );
        assert!(eval_to_value("pivot_low(close, 1)", &ctx)
            .unwrap()
            .is_null());
    }

    #[test]
    fn us_session_aggregates_exclude_bars_outside_the_selected_session() {
        use chrono::TimeZone;
        let et = |h, m| chrono_tz::America::New_York.with_ymd_and_hms(2024, 7, 1, h, m, 0).unwrap().timestamp();
        // Chronological pre/regular/after line: start 08:00 (vol 7), 09:30 (vol 3), 16:00 (vol 9).
        let candles = [
            Candle::new(et(8, 0), 1.0, 1.0, 1.0, 1.0, 7.0),
            Candle::new(et(9, 30), 2.0, 2.0, 2.0, 2.0, 3.0),
            Candle::new(et(16, 0), 3.0, 3.0, 3.0, 3.0, 9.0),
        ];
        let state = BTreeMap::from([
            ("__n2_session_timezone".to_string(), Value::String("America/New_York".into())),
            ("__n2_market_session".to_string(), Value::String("regular".into())),
        ]);
        assert_eq!(session_field_value_with_state(&candles[..1], "volume", &state), None);
        assert_eq!(session_field_value_with_state(&candles[..2], "volume", &state), Some(3.0));
        assert_eq!(session_field_value_with_state(&candles[..3], "volume", &state), None);
        let series = historical_session_series(&candles, "volume", &state);
        assert!(series[0].is_nan() && series[1] == 3.0 && series[2].is_nan());
    }

    /// 5-minute US bars on 2024-07-01 (EDT). Pre-market highs are 500+i, every
    /// other bar's high is 100+i so the session that produced a value is visible.
    fn orb_us_bars(from: (u32, u32), count: usize, base: f64, day: u32) -> Vec<Candle> {
        use chrono::TimeZone;
        let start = chrono_tz::America::New_York
            .with_ymd_and_hms(2024, 7, day, from.0, from.1, 0)
            .unwrap()
            .timestamp();
        (0..count)
            .map(|i| {
                let high = base + i as f64;
                Candle::new(start + 300 * i as i64, high - 0.5, high, high - 1.0, high - 0.5, 1.0)
            })
            .collect()
    }

    fn orb_value(session: &str, zone: &str, candles: &[Candle], cursor: usize, want_high: bool) -> Value {
        let state = BTreeMap::from([
            ("__n2_session_timezone".to_string(), Value::String(zone.into())),
            ("__n2_market_session".to_string(), Value::String(session.into())),
        ]);
        let params = BTreeMap::new();
        let indicators = HashMap::new();
        let fundamentals = BTreeMap::<String, f64>::new();
        let ctx = ExpressionContext {
            candles,
            state: &state,
            params: &params,
            indicator_series: &indicators,
            fundamentals: &fundamentals,
            cursor,
        };
        ctx.opening_range(30.0, want_high)
    }

    #[test]
    fn us_opening_range_follows_the_selected_session_window() {
        // premarket 04:00..09:25 (66 bars), regular 09:30..10:25 (12 bars), after 16:00 (4 bars)
        let mut candles = orb_us_bars((4, 0), 66, 500.0, 1);
        candles.extend(orb_us_bars((9, 30), 12, 100.0, 1));
        candles.extend(orb_us_bars((16, 0), 4, 300.0, 1));
        let ny = "America/New_York";
        // regular: premarket bar (08:00) has no opening range; 10:00 bar sees 09:30..09:55.
        assert!(orb_value("regular", ny, &candles, 48, true).is_null());
        assert_eq!(orb_value("regular", ny, &candles, 72, true).as_f64(), Some(105.0));
        assert_eq!(orb_value("regular", ny, &candles, 72, false).as_f64(), Some(99.0));
        // after-hours bar is outside the regular window.
        assert!(orb_value("regular", ny, &candles, 79, true).is_null());
        // premarket: 04:00..04:25.
        assert_eq!(orb_value("premarket", ny, &candles, 12, true).as_f64(), Some(505.0));
        // after: 16:00..16:25 cursor at 16:15.
        assert_eq!(orb_value("after", ny, &candles, 81, true).as_f64(), Some(303.0));
    }

    #[test]
    fn us_opening_range_daytime_needs_daytime_bars_and_starts_at_2000() {
        let mut candles = orb_us_bars((9, 30), 6, 100.0, 1);
        let ny = "America/New_York";
        // No daytime bars: the current regular bar is outside the daytime window.
        assert!(orb_value("daytime", ny, &candles, 5, true).is_null());
        // 20:00 start, crossing ET midnight into the same trading date.
        candles.extend(orb_us_bars((23, 40), 8, 10.0, 1));
        let last = candles.len() - 1;
        assert_eq!(orb_value("daytime", ny, &candles, last, true).as_f64(), Some(15.0));
        assert_eq!(orb_value("daytime", ny, &candles, last, false).as_f64(), Some(9.0));
    }

    #[test]
    fn non_us_opening_range_keeps_the_first_day_bar_reference() {
        let candles = orb_us_bars((4, 0), 20, 500.0, 1);
        // Korean session: untouched, the first bar of the day is the start.
        assert_eq!(orb_value("J", "Asia/Seoul", &candles, 19, true).as_f64(), Some(505.0));
    }

    fn f1_ctx() -> ExpressionContext<'static> {
        // close = 12 (see sample_context); `rsi` is a plain state number here.
        let mut ctx = sample_context();
        let mut state = ctx.state.clone();
        state.insert("rsi".to_string(), serde_json::json!(25.0));
        state.insert("rsi_high".to_string(), serde_json::json!(80.0));
        ctx.state = Box::leak(Box::new(state));
        ctx
    }

    #[test]
    fn f1_word_aliases_evaluate_both_sides() {
        let ctx = f1_ctx();
        assert!(eval_to_bool("close > 1 and state.rsi < 30", &ctx).unwrap());
        assert!(!eval_to_bool("close > 1 and state.rsi_high < 30", &ctx).unwrap());
        assert!(eval_to_bool("close < 1 or state.rsi < 30", &ctx).unwrap());
        assert!(eval_to_bool("not close < 1", &ctx).unwrap());
        // `and` binds tighter than `or`.
        assert!(eval_to_bool("close > 1 or close < 1 and close < 0", &ctx).unwrap());
    }

    #[test]
    fn f1_trailing_or_unknown_tokens_are_rejected_with_position() {
        for (input, needle) in [
            ("close > 1 foo state.rsi < 30", "position 10"),
            ("close > 1 and", "end of expression"),
            ("close > 1 2", "position 10"),
            ("close > 1 )", "position 10"),
            ("close > 1 # 2", "position 10"),
            ("(close > 1", "end of expression"),
            ("max(1, 2", "end of expression"),
            ("close[0", "end of expression"),
        ] {
            let error = validate_expression(input).expect_err(input);
            assert!(error.contains(needle), "{input}: {error}");
        }
        assert!(validate_expression("close > 1 foo").unwrap_err().contains("`foo`"));
    }

    #[test]
    fn f1_minus_after_operand_is_subtraction() {
        let ctx = sample_context(); // close = 12, open = 10
        assert!(eval_to_bool("close-1 == 11", &ctx).unwrap());
        assert!(eval_to_bool("(close+open)-1 == 21", &ctx).unwrap());
        assert!(eval_to_bool("close[0]-1 == 11", &ctx).unwrap());
        assert!(eval_to_bool("-1 + close == 11", &ctx).unwrap());
        assert!(eval_to_bool("close - -1 == 13", &ctx).unwrap());
        assert!(eval_to_bool("max(-1, close-1) == 11", &ctx).unwrap());
    }
}
