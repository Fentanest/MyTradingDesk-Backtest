//! Typed C1 gate for the legacy staged strategy evaluator. Stage priority is
//! preserved, while an unavailable exit cannot turn into false and admit a
//! scale-in. External protection remains owned by watch_bot after this result.

use crate::{
    c1_preparation::requirements::{self, Checked, Requirement, Unavailable},
    candle::Candle,
    dsl::{Condition, Operand, RelOp},
};

use super::{Action, SignalResult};

fn operand_requirement(operand: &Operand, offset: u64) -> Checked<Requirement> {
    match operand {
        Operand::Number(value) if value.is_finite() => Ok(Requirement {
            bars: 0,
            window_authority: false,
            grouped: false,
            recursive: false,
        }),
        Operand::Number(_) => Err(Unavailable::Parameter),
        Operand::Var(name)
            if matches!(
                name.trim().to_ascii_lowercase().as_str(),
                "open" | "high" | "low" | "close" | "price" | "volume" | "change"
            ) =>
        {
            Ok(Requirement {
                bars: requirements::add(1, offset)?,
                window_authority: false,
                grouped: false,
                recursive: false,
            })
        }
        Operand::Var(_) => Err(Unavailable::UnsupportedRequirement),
        Operand::Indicator { name, params } => {
            requirements::native(&name.trim().to_ascii_lowercase(), params, offset)
        }
    }
}

fn condition_requirement(condition: &Condition) -> Checked<Requirement> {
    let mut combined = Requirement {
        bars: 0,
        window_authority: false,
        grouped: false,
        recursive: false,
    };
    for expression in &condition.exprs {
        let offset = u64::from(matches!(
            expression.op,
            RelOp::CrossAbove | RelOp::CrossBelow
        ));
        for operand in [&expression.left, &expression.right] {
            let requirement = operand_requirement(operand, offset)?;
            combined.bars = combined.bars.max(requirement.bars);
            combined.window_authority |= requirement.window_authority;
            combined.grouped |= requirement.grouped;
            combined.recursive |= requirement.recursive;
        }
    }
    requirements::count(combined.bars)?;
    Ok(combined)
}

fn ready<'a>(rows: Checked<&'a [Candle]>, condition: &Condition) -> Checked<&'a [Candle]> {
    let rows = rows?;
    let requirement = condition_requirement(condition)?;
    if requirement.window_authority {
        return Err(Unavailable::WindowAuthority);
    }
    requirements::count(rows.len() as u64)?;
    if rows.len() < requirement.bars as usize {
        return Err(Unavailable::Insufficient);
    }
    // LEAN ADX may wait beyond WarmUpPeriod: zero DI sum does not advance
    // its internal Wilder average. Preserve missing instead of admitting scale-in.
    for expression in &condition.exprs {
        let dynamic_ready = [&expression.left, &expression.right].iter().any(|operand| {
            matches!(operand, Operand::Indicator { name, .. }
                if matches!(name.to_ascii_lowercase().as_str(), "adx" | "adx_plus_di" | "adx_minus_di" | "adxr"))
        });
        if dynamic_ready && crate::dsl::eval_expr(expression, rows).is_none() {
            return Err(Unavailable::Insufficient);
        }
    }
    Ok(rows)
}

fn unavailable(code: &str, reason: Unavailable) -> SignalResult {
    SignalResult {
        code: code.to_string(),
        name: code.to_string(),
        action: Action::Hold,
        strength: 0.0,
        reason: format!("observed input unavailable: {reason:?}"),
    }
}

pub fn evaluate_staged_observed(
    code: &str,
    rows: Checked<&[Candle]>,
    entry: Option<&Condition>,
    trading: Option<&Condition>,
    exit: Option<&Condition>,
    holding_qty: u64,
) -> SignalResult {
    if holding_qty > 0 {
        if let Some(exit) = exit {
            let rows = match ready(rows.clone(), exit) {
                Ok(rows) => rows,
                Err(reason) => return unavailable(code, reason),
            };
            let signal = super::evaluate_staged(code, rows, None, None, Some(exit), holding_qty);
            if matches!(signal.action, Action::Sell) {
                return signal;
            }
        }
        if let Some(trading) = trading {
            let rows = match ready(rows, trading) {
                Ok(rows) => rows,
                Err(reason) => return unavailable(code, reason),
            };
            return super::evaluate_staged(code, rows, None, Some(trading), None, holding_qty);
        }
        return super::evaluate_staged(code, &[], None, None, None, holding_qty);
    }
    let Some(entry) = entry else {
        return super::evaluate_staged(code, &[], None, None, None, holding_qty);
    };
    match ready(rows, entry) {
        Ok(rows) => super::evaluate_staged(code, rows, Some(entry), None, None, holding_qty),
        Err(reason) => unavailable(code, reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::{self, Logic};

    #[test]
    fn unavailable_exit_cannot_become_scale_in() {
        let trading = dsl::parse_condition("close > 0", Logic::And).unwrap();
        let exit = dsl::parse_condition("sma(20) < close", Logic::Or).unwrap();
        let rows = [Candle::new(1, 1.0, 1.0, 1.0, 1.0, 1.0)];
        let signal =
            evaluate_staged_observed("SYNTH", Ok(&rows), None, Some(&trading), Some(&exit), 1);
        assert!(matches!(signal.action, Action::Hold));
        assert!(signal.reason.contains("Insufficient"));
    }

    #[test]
    fn actual_prefix_cap_precedes_indicator_evaluation() {
        let entry = dsl::parse_condition("close > 0", Logic::And).unwrap();
        let rows = vec![Candle::new(1, 1.0, 1.0, 1.0, 1.0, 1.0); 100_001];
        let signal = evaluate_staged_observed("SYNTH", Ok(&rows), Some(&entry), None, None, 0);
        assert!(matches!(signal.action, Action::Hold));
        assert!(signal.reason.contains("RequirementLimit"));
    }
}
