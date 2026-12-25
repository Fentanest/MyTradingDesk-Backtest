//! C1 candidate evaluation over the existing parser and primitive evaluator.
//! Not a second expression grammar. Unknown dependencies never become ordinary
//! Null; actual short-circuit/hit order is retained before inspecting older data.
//! C1 review R1: only raw price leaves may default to one observation. A cached
//! numeric indicator is not requirement evidence; missing rows are RegistryMissing,
//! while expressions outside the supported input surface stay UnsupportedRequirement.
use super::*;
use crate::c1_preparation::requirements::{add, integer, Checked, Unavailable};
use crate::graph_runtime::is_price_field;
use std::collections::HashSet;
pub struct Facts {
    pub requirements: HashMap<String, u64>,
    pub unavailable: HashSet<usize>,
    pub session: Option<BTreeMap<String, Value>>,
    pub root_cursor: usize,
}
impl Facts {
    pub fn new(cursor: usize) -> Self {
        Self {
            requirements: HashMap::new(),
            unavailable: HashSet::new(),
            session: None,
            root_cursor: cursor,
        }
    }
}
pub fn evaluate(input: &str, ctx: &ExpressionContext<'_>, facts: &Facts) -> Checked<Value> {
    let expr = Parser::from_input(input)
        .and_then(|mut p| p.parse_complete())
        .map_err(|_| Unavailable::UnsupportedRequirement)?;
    checked(&expr, ctx, facts)
}
fn primitive(e: &Expr, c: &ExpressionContext<'_>) -> Checked<Value> {
    eval_expr(e, c).map_err(|_| Unavailable::UnsupportedRequirement)
}
fn leaf(name: &str, c: &ExpressionContext<'_>, f: &Facts) -> Checked<Value> {
    if name.starts_with("session.") {
        return f
            .session
            .as_ref()
            .and_then(|m| m.get(name.trim_start_matches("session.")))
            .cloned()
            .ok_or(Unavailable::WindowAuthority);
    }
    if is_price_field(name)
        || c.indicator_series.contains_key(name)
        || f.requirements.contains_key(name)
    {
        let r = match f.requirements.get(name).copied() {
            Some(required) => required,
            None if is_price_field(name) => 1,
            None => return Err(Unavailable::RegistryMissing),
        };
        let offset = f
            .root_cursor
            .checked_sub(c.cursor)
            .ok_or(Unavailable::InvalidInput)? as u64;
        add(r, offset)?;
        if (c.cursor as u64) + 1 < r || c.candles.is_empty() {
            return Err(Unavailable::Insufficient);
        }
        if f.unavailable
            .iter()
            .any(|i| *i <= c.cursor && *i >= c.cursor + 1 - r as usize)
        {
            return Err(Unavailable::ExplicitGap);
        }
        let v = resolve_symbol(name, c);
        if number(&v).filter(|v| v.is_finite()).is_none() {
            return Err(Unavailable::InvalidInput);
        };
        return Ok(v);
    }
    if name.starts_with('$')
        || name.starts_with("state.")
        || name.starts_with("event.")
        || name.starts_with("fund.")
        || ["true", "false", "null"].contains(&name)
    {
        return Ok(resolve_symbol(name, c));
    }
    if name == "weekday" {
        return Ok(c.weekday_value());
    }
    Err(Unavailable::UnsupportedRequirement)
}
fn checked(e: &Expr, c: &ExpressionContext<'_>, f: &Facts) -> Checked<Value> {
    match e {
        Expr::Literal(v) => Ok(v.clone()),
        Expr::Symbol(n) => leaf(n, c, f),
        Expr::Indexed { base, index } => {
            if base.starts_with("state.") || base.starts_with('$') {
                return Ok(Value::Null);
            }
            let v = checked(index, c, f)?;
            let k = integer(number(&v).ok_or(Unavailable::Parameter)?, 0)?;
            add(k, 1)?;
            let cursor = c
                .cursor
                .checked_sub(k as usize)
                .ok_or(Unavailable::Insufficient)?;
            let shifted = ExpressionContext { cursor, ..*c };
            leaf(base, &shifted, f)
        }
        Expr::Unary { op, expr } => {
            let v = checked(expr, c, f)?;
            primitive(
                &Expr::Unary {
                    op,
                    expr: Box::new(Expr::Literal(v)),
                },
                c,
            )
        }
        Expr::Binary { left, op, right } => {
            let l = checked(left, c, f)?;
            if (*op == "??" && !l.is_null())
                || (*op == "&&" && !truthy(&l))
                || (*op == "||" && truthy(&l))
            {
                return if *op == "??" {
                    Ok(l)
                } else {
                    Ok(Value::Bool(truthy(&l)))
                };
            }
            let r = checked(right, c, f)?;
            primitive(
                &Expr::Binary {
                    left: Box::new(Expr::Literal(l)),
                    op,
                    right: Box::new(Expr::Literal(r)),
                },
                c,
            )
        }
        Expr::Call { name, args } => {
            if name == "bars_since" {
                let [expr] = args.as_slice() else {
                    return Err(Unavailable::Parameter);
                };
                for d in 0..=c.cursor {
                    add(d as u64, 1)?;
                    let shifted = ExpressionContext {
                        cursor: c.cursor - d,
                        ..*c
                    };
                    let v = checked(expr, &shifted, f)?;
                    if truthy(&v) {
                        return Ok(Value::from(d as u64));
                    }
                }
                return Ok(Value::Null);
            }
            if ["orb_high", "orb_low"].contains(&name.as_str()) {
                // Session authority values are supplied by the N2-scoped observation helper;
                // do not invoke the legacy KST/first-observed session grouping for US data.
                let [a] = args.as_slice() else {
                    return Err(Unavailable::Parameter);
                };
                let window = integer(number(&checked(a, c, f)?).ok_or(Unavailable::Parameter)?, 1)?;
                return f
                    .session
                    .as_ref()
                    .and_then(|m| m.get(&format!("{name}:{window}")))
                    .cloned()
                    .ok_or(Unavailable::WindowAuthority);
            }
            if [
                "highest",
                "lowest",
                "slope",
                "rising",
                "falling",
                "pivot_high",
                "pivot_low",
            ]
            .contains(&name.as_str())
            {
                let pivot = name.starts_with("pivot_");
                if (!pivot && args.len() != 2) || (pivot && args.len() != 2 && args.len() != 3) {
                    return Err(Unavailable::Parameter);
                }
                let mut literal = Vec::new();
                let mut sizes = Vec::new();
                for a in &args[1..] {
                    let n = integer(number(&checked(a, c, f)?).ok_or(Unavailable::Parameter)?, 1)?;
                    sizes.push(n);
                    literal.push(Expr::Literal(Value::from(n)));
                }
                let width = if pivot {
                    add(add(sizes[0], *sizes.get(1).unwrap_or(&sizes[0]))?, 1)?
                } else {
                    sizes[0]
                };
                add(width, (f.root_cursor - c.cursor) as u64)?;
                if c.cursor + 1 < width as usize {
                    return Err(Unavailable::Insufficient);
                }
                let alias = "__c1_checked_window".to_string();
                let start = c.cursor + 1 - width as usize;
                let mut values = vec![f64::NAN; width as usize];
                for d in 0..width as usize {
                    let shifted = ExpressionContext {
                        cursor: c.cursor - d,
                        ..*c
                    };
                    let v = checked(&args[0], &shifted, f)?;
                    values[shifted.cursor - start] = number(&v)
                        .filter(|n| n.is_finite())
                        .ok_or(Unavailable::InvalidInput)?;
                }
                let cache = HashMap::from([(alias.clone(), values)]);
                let scoped = ExpressionContext {
                    candles: &c.candles[start..=c.cursor],
                    cursor: width as usize - 1,
                    indicator_series: &cache,
                    ..*c
                };
                let mut rewritten = vec![Expr::Symbol(alias)];
                rewritten.extend(literal);
                return primitive(
                    &Expr::Call {
                        name: name.clone(),
                        args: rewritten,
                    },
                    &scoped,
                );
            }
            if name == "all_true" || name == "any_true" {
                let [expr, window] = args.as_slice() else {
                    return Err(Unavailable::Parameter);
                };
                let n = quantifier_window(&checked(window, c, f)?, name)
                    .map_err(|_| Unavailable::Parameter)? as u64;
                add(n, (f.root_cursor - c.cursor) as u64)?;
                if (c.cursor as u64) + 1 < n {
                    return Err(Unavailable::Insufficient);
                }
                let (mut all_hit, mut any_hit) = (true, false);
                for d in 0..n as usize {
                    let shifted = ExpressionContext {
                        cursor: c.cursor - d,
                        ..*c
                    };
                    let hit = truthy(&checked(expr, &shifted, f)?);
                    all_hit &= hit;
                    any_hit |= hit;
                }
                return Ok(Value::Bool(if name == "all_true" { all_hit } else { any_hit }));
            }
            if name == "weekday" {
                return if args.is_empty() {
                    Ok(c.weekday_value())
                } else {
                    Err(Unavailable::Parameter)
                };
            }
            if ["abs", "round", "floor", "ceil", "sqrt"].contains(&name.as_str()) {
                let args = args
                    .iter()
                    .map(|a| checked(a, c, f).map(Expr::Literal))
                    .collect::<Checked<Vec<_>>>()?;
                return primitive(
                    &Expr::Call {
                        name: name.clone(),
                        args,
                    },
                    c,
                );
            }
            if name != "max" && name != "min" {
                return Err(Unavailable::UnsupportedRequirement);
            }
            let args = args
                .iter()
                .map(|a| checked(a, c, f).map(Expr::Literal))
                .collect::<Checked<Vec<_>>>()?;
            primitive(
                &Expr::Call {
                    name: name.clone(),
                    args,
                },
                c,
            )
        }
    }
}
/// Stable requirement binding over the actual parsed AST. Whitespace is not a
/// semantic input; operand/argument order and resolved parameters are.
#[cfg(test)]
pub fn binding(input: &str, ctx: &ExpressionContext<'_>) -> Checked<Value> {
    fn visit(e: &Expr, c: &ExpressionContext<'_>) -> Value {
        match e {
            Expr::Literal(v) => serde_json::json!({"kind":"literal","value":v}),
            Expr::Symbol(name) => {
                if name.starts_with('$') {
                    serde_json::json!({"kind":"parameter","name":name,"resolved":resolve_symbol(name,c)})
                } else {
                    serde_json::json!({"kind":"symbol","name":name})
                }
            }
            Expr::Unary { op, expr } => {
                serde_json::json!({"kind":"unary","op":op,"expr":visit(expr,c)})
            }
            Expr::Binary { left, op, right } => {
                serde_json::json!({"kind":"binary","op":op,"left":visit(left,c),"right":visit(right,c)})
            }
            Expr::Indexed { base, index } => {
                serde_json::json!({"kind":"indexed","base":base,"index":visit(index,c)})
            }
            Expr::Call { name, args } => {
                serde_json::json!({"kind":"call","name":name,"args":args.iter().map(|a|visit(a,c)).collect::<Vec<_>>()})
            }
        }
    }
    let e = Parser::from_input(input)
        .and_then(|mut p| p.parse_complete())
        .map_err(|_| Unavailable::UnsupportedRequirement)?;
    Ok(visit(&e, ctx))
}


#[cfg(test)]
mod tests {
    use super::*;

    fn run(input: &str, unavailable: &[usize], requirement: Option<u64>) -> Checked<Value> {
        let candles: Vec<Candle> = (0..6)
            .map(|i| {
                let c = 10.0 + i as f64;
                // 2026-12-14 (Mon) 00:00 UTC .. daily-style stamps, KST default zone
                Candle::new(1_797_206_400 + i * 86_400 / 2, c, c + 1.0, c - 1.0, c, 1.0)
            })
            .collect();
        let state = BTreeMap::new();
        let params = BTreeMap::new();
        let mut cache = HashMap::new();
        cache.insert("sig".to_string(), vec![1.0; 6]);
        let fundamentals = BTreeMap::new();
        let ctx = ExpressionContext {
            candles: &candles,
            state: &state,
            params: &params,
            indicator_series: &cache,
            fundamentals: &fundamentals,
            cursor: 5,
        };
        let mut facts = Facts::new(5);
        if let Some(r) = requirement {
            facts.requirements.insert("sig".into(), r);
        }
        facts.unavailable.extend(unavailable.iter().copied());
        evaluate(input, &ctx, &facts)
    }

    #[test]
    fn math_and_weekday_evaluate() {
        assert_eq!(run("abs(-2) + sqrt(9)", &[], None), Ok(Value::from(5.0)));
        assert_eq!(run("floor(close / 4) == 3", &[], None), Ok(Value::Bool(true)));
        assert!(run("sqrt(-1)", &[], None).is_err());
        assert_eq!(run("weekday() >= 1 && weekday() <= 7", &[], None), Ok(Value::Bool(true)));
        assert_eq!(run("weekday(1)", &[], None), Err(Unavailable::Parameter));
    }

    #[test]
    fn quantifiers_evaluate_whole_window() {
        assert_eq!(run("all_true(close > 10, 5)", &[], None), Ok(Value::Bool(true)));
        assert_eq!(run("all_true(close > 11, 5)", &[], None), Ok(Value::Bool(false)));
        assert_eq!(run("any_true(close > 14, 5)", &[], None), Ok(Value::Bool(true)));
        assert_eq!(run("any_true(close > 99, 5)", &[], None), Ok(Value::Bool(false)));
        assert_eq!(run("all_true(close > 0, 7)", &[], None), Err(Unavailable::Insufficient));
        assert_eq!(run("all_true(close > 0, 0)", &[], None), Err(Unavailable::Parameter));
        assert_eq!(run("any_true(close > 0, 1.5)", &[], None), Err(Unavailable::Parameter));
        assert_eq!(run("all_true(close > 0)", &[], None), Err(Unavailable::Parameter));
    }

    #[test]
    fn quantifiers_block_unobserved_or_stale_window_bars() {
        // bar 3 is an explicit gap: window of 3 covers bars 5,4,3 -> blocked, even for any_true
        assert_eq!(run("all_true(close > 0, 3)", &[3], None), Err(Unavailable::ExplicitGap));
        assert_eq!(run("any_true(sig > 0, 3)", &[3], Some(1)), Err(Unavailable::ExplicitGap));
        assert_eq!(run("all_true(sig > 0, 3)", &[3], Some(1)), Err(Unavailable::ExplicitGap));
        assert_eq!(run("any_true(sig > 0, 3)", &[2], Some(1)), Ok(Value::Bool(true)));
        // indicator without requirement evidence is never silently accepted
        assert_eq!(run("all_true(sig > 0, 3)", &[], None), Err(Unavailable::RegistryMissing));
        // a hit on the newest bar does not hide an unobserved older bar
        assert_eq!(run("any_true(sig > 0, 4)", &[2], Some(1)), Err(Unavailable::ExplicitGap));
        // inner requirement longer than the history reachable from the oldest window bar
        assert_eq!(run("all_true(sig > 0, 5)", &[], Some(3)), Err(Unavailable::Insufficient));
    }
}
