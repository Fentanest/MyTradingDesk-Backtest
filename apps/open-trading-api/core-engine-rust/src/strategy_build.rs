//! Custom-strategy artifact builder: DSL conditions → YAML strategy doc.
//!
//! Extracted from `main.rs`. Pure functions used by the
//! `/api/strategy/build` and `/api/strategy/preview` handlers.

use std::path::PathBuf;

use crate::{dsl, parser};

#[derive(Debug, Clone)]
pub(crate) struct BuiltStrategyArtifact {
    pub(crate) strategy_id: String,
    pub(crate) name: String,
    pub(crate) file_name: String,
    pub(crate) buy_dsl: String,
    pub(crate) sell_dsl: String,
    pub(crate) required_days: usize,
    pub(crate) yaml: String,
}

pub(crate) fn build_custom_strategy_artifact(
    raw_name: &str,
    buy_condition: &str,
    sell_condition: Option<&str>,
) -> Result<BuiltStrategyArtifact, String> {
    let strategy_name = raw_name.trim();
    if strategy_name.is_empty() {
        return Err("전략 이름이 비어 있습니다".to_string());
    }
    let buy_raw = buy_condition.trim();
    if buy_raw.is_empty() {
        return Err("매수 조건이 없습니다".to_string());
    }
    let buy = dsl::parse_condition(buy_raw, dsl::Logic::And).map_err(|err| err.to_string())?;
    let sell = match sell_condition
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => {
            Some(dsl::parse_condition(value, dsl::Logic::And).map_err(|err| err.to_string())?)
        }
        None => None,
    };

    let strategy_id = format!("custom_{}", sanitize_strategy_name(strategy_name));
    let file_name = format!("{strategy_id}.kis.yaml");
    let required_days = condition_required_days(&buy, "entry")?
        .max(sell.as_ref().map(|c| condition_required_days(c, "exit")).transpose()?.unwrap_or(10))
        .max(10);
    let buy_dsl = buy.to_string();
    let sell_dsl = sell
        .as_ref()
        .map(|condition| condition.to_string())
        .unwrap_or_default();

    let strategy_doc = parser::KisStrategy {
        version: Some("1.1".to_string()),
        watch_bot: None,
        ui: None,
        metadata: parser::Metadata {
            name: strategy_name.to_string(),
            description: Some(build_strategy_description(&buy_dsl, &sell_dsl)),
            author: Some("mytradingdesk builder".to_string()),
            tags: Some(vec!["custom".to_string(), "builder".to_string()]),
            ..Default::default()
        },
        strategy: parser::Strategy {
            // 빌더가 만드는 전략은 아직 진입 크기를 안 싣는다(전략 기본값 없음).
            position_sizing: None,
            id: strategy_id.clone(),
            category: "custom".to_string(),
            version: None,
            builder_mode: None,
            param_groups: None,
            params: None,
            state: None,
            graph: None,
            indicators: None,
            candlesticks: None,
            entry: Some(dsl_condition_to_logic_node(&buy)),
            trading: None,
            exit: sell.as_ref().map(dsl_condition_to_logic_node),
        },
        risk: None,
    };
    let yaml = parser::to_yaml_str(&strategy_doc).map_err(|err| err.to_string())?;

    Ok(BuiltStrategyArtifact {
        strategy_id,
        name: strategy_name.to_string(),
        file_name,
        buy_dsl,
        sell_dsl,
        required_days,
        yaml,
    })
}

fn build_strategy_description(buy_dsl: &str, sell_dsl: &str) -> String {
    let mut parts = vec![format!("매수: {buy_dsl}")];
    if !sell_dsl.trim().is_empty() {
        parts.push(format!("매도: {sell_dsl}"));
    }
    parts.join(" / ")
}

fn sanitize_strategy_name(raw: &str) -> String {
    let mut normalized = String::new();
    let mut previous_was_separator = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_lowercase());
            previous_was_separator = false;
            continue;
        }
        if previous_was_separator {
            continue;
        }
        normalized.push('_');
        previous_was_separator = true;
    }
    let normalized = normalized.trim_matches('_').to_string();
    let mut sanitized = if normalized.is_empty() {
        "builder".to_string()
    } else {
        normalized
    };
    if sanitized
        .chars()
        .next()
        .map(|ch| ch.is_ascii_digit())
        .unwrap_or(false)
    {
        sanitized = format!("strategy_{sanitized}");
    }
    sanitized.chars().take(64).collect()
}

pub(crate) fn strategy_candidates(data_root: &str, id: &str) -> Vec<PathBuf> {
    let mut ids = vec![id.trim().to_string()];
    if let Some(custom_name) = id.trim().strip_prefix("custom:") {
        ids.push(format!("custom_{}", sanitize_strategy_name(custom_name)));
    }
    if let Some(custom_name) = id.trim().strip_prefix("custom_") {
        ids.push(format!("custom:{custom_name}"));
    }

    let mut candidates = Vec::new();
    for alias in ids {
        candidates.push(
            PathBuf::from(data_root)
                .join("shared/strategies")
                .join(format!("{alias}.kis.yaml")),
        );
        candidates.push(
            PathBuf::from(data_root)
                .join("shared/strategies")
                .join(format!("{alias}.yaml")),
        );
        candidates.push(
            PathBuf::from(data_root)
                .join("backtester/templates")
                .join(format!("{alias}.kis.yaml")),
        );
        candidates.push(
            PathBuf::from("/opt/mytradingdesk/default-templates").join(format!("{alias}.kis.yaml")),
        );
        candidates.push(PathBuf::from("backtester/templates").join(format!("{alias}.kis.yaml")));
        candidates.push(PathBuf::from("../backtester/templates").join(format!("{alias}.kis.yaml")));
    }
    candidates
}

fn dsl_condition_to_logic_node(condition: &dsl::Condition) -> parser::LogicNode {
    parser::LogicNode {
        logic: match condition.logic {
            dsl::Logic::And => "AND".to_string(),
            dsl::Logic::Or => "OR".to_string(),
        },
        conditions: condition
            .exprs
            .iter()
            .map(|expr| parser::Condition {
                indicator: operand_to_string(&expr.left),
                operator: relop_to_string(&expr.op).to_string(),
                compare_to: match expr.right {
                    dsl::Operand::Number(_) => None,
                    _ => Some(operand_to_yaml_value(&expr.right)),
                },
                value: match expr.right {
                    dsl::Operand::Number(_) => Some(operand_to_yaml_value(&expr.right)),
                    _ => None,
                },
                output: None,
                compare_output: None,
                series_target: None,
                series_timeframe: None,
                candle_reference: None,
                candle_offset_bars: None,
                action: None,
                sizing_basis: None,
                sizing_value: None,
                ..Default::default()
            })
            .collect(),
    }
}

fn operand_to_string(operand: &dsl::Operand) -> String {
    match operand {
        dsl::Operand::Number(number) => number.to_string(),
        dsl::Operand::Var(name) => name.clone(),
        dsl::Operand::Indicator { name, params } => {
            let rendered = params
                .iter()
                .map(|value| {
                    let mut text = value.to_string();
                    if text.ends_with(".0") {
                        text.truncate(text.len().saturating_sub(2));
                    }
                    text
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{name}({rendered})")
        }
    }
}

fn operand_to_yaml_value(operand: &dsl::Operand) -> serde_yaml::Value {
    match operand {
        dsl::Operand::Number(number) => {
            serde_yaml::to_value(number).unwrap_or(serde_yaml::Value::Null)
        }
        _ => serde_yaml::Value::String(operand_to_string(operand)),
    }
}

fn relop_to_string(op: &dsl::RelOp) -> &'static str {
    match op {
        dsl::RelOp::Gt => "greater_than",
        dsl::RelOp::Lt => "less_than",
        dsl::RelOp::Ge => "greater_equal",
        dsl::RelOp::Le => "less_equal",
        dsl::RelOp::Eq => "equals",
        dsl::RelOp::Ne => "not_equal",
        dsl::RelOp::CrossAbove => "cross_above",
        dsl::RelOp::CrossBelow => "cross_below",
    }
}

fn condition_required_days(condition: &dsl::Condition, stage: &str) -> Result<usize, String> {
    let mut days = 10usize;
    for (i, expr) in condition.exprs.iter().enumerate() {
        days = days.max(operand_required_days(&expr.left, &format!("{stage}.conditions[{i}].left"))?.saturating_add(10));
        days = days.max(operand_required_days(&expr.right, &format!("{stage}.conditions[{i}].right"))?.saturating_add(10));
    }
    Ok(days)
}

fn operand_required_days(operand: &dsl::Operand, path: &str) -> Result<usize, String> {
    Ok(match operand {
        dsl::Operand::Indicator { name, params } => {
            let period = |index: usize, fallback: usize| -> usize {
                params
                    .get(index)
                    .map(|value| value.max(0.0) as usize)
                    .filter(|value| *value > 0)
                    .unwrap_or(fallback)
            };
            match name.to_ascii_lowercase().as_str() {
                "ad" | "adl" | "adx" | "adx_plus_di" | "adx_minus_di" | "adxr" | "cho" | "cmf"
                | "force" | "kvo" | "kvo_signal" | "mfi" | "natr" | "supertrend" |
                "kst" | "kst_signal" | "ppo" | "ppo_signal" | "ppo_hist"
            | "schaff" | "stochrsi" | "stochrsi_k" | "stochrsi_d"
            | "tsi" | "tsi_signal" | "ultosc" | "regression" | "regression_slope" | "regression_intercept" |
                "ao" | "bop" | "cmo" | "coppock" | "dpo"
                | "fisher" | "logr" | "trix" | "mass_index" | "chop" |
                "alma" | "dema" | "frama" | "hma" | "kama" | "lwma"
                | "t3" | "tema" | "trima" | "vidya" | "wma" | "zlema" => {
                    crate::c1_preparation::requirements::native(&name.to_ascii_lowercase(), params, 0)
                        .map(|requirement| requirement.bars as usize)
                        .map_err(|reason| crate::c1_preparation::requirements::u36_parameter_error(name, path, &reason))?
                }
                "macd" | "macd_signal" | "macd_hist" => period(1, 26).saturating_add(period(2, 9)),
                "bb_upper" | "bb_middle" | "bb_lower" | "ma" | "sma" | "ema" | "rsi" | "atr"
                | "stoch_k" | "stoch_d" | "highest" | "lowest" | "momentum" | "roc" => {
                    period(0, 20)
                }
                "atr_trailing_stop" => period(0, 14)
                    .max(period(1, 20).saturating_add(period(3, 1)))
                    .saturating_add(2),
                "highest_high"
                | "lowest_low"
                | "high_pullback_level"
                | "low_rebound_level"
                | "high_breakout_level" => period(0, 20).saturating_add(period(1, 1)),
                _ => period(0, 10),
            }
        }
        _ => 0,
    })
}
