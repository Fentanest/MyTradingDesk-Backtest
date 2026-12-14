//! U8: freeze job/default values; never invent a WTS exit-policy ordering.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::parser::KisStrategy;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct JobRiskPolicy {
    pub risk: Option<serde_json::Map<String, Value>>,
    pub auto_sell: Option<bool>,
    pub protective_stop_price: Option<f64>,
    pub protective_take_profit_price: Option<f64>,
    pub entry_allowed_after_hhmm: Option<String>,
    pub entry_allowed_before_hhmm: Option<String>,
    pub force_exit_at_hhmm: Option<String>,
    pub allow_overnight: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectiveRiskPolicy {
    pub auto_sell: bool,
    pub protective_stop_price: Option<f64>,
    pub protective_take_profit_price: Option<f64>,
    pub entry_after: Option<u32>,
    pub entry_before: Option<u32>,
    pub force_exit: Option<u32>,
    pub allow_overnight: bool,
    pub max_position_size: Option<f64>,
    pub snapshot: Value,
    pub sources: BTreeMap<String, String>,
    pub unresolved: Vec<String>,
}

impl Default for EffectiveRiskPolicy {
    fn default() -> Self {
        Self {
            auto_sell: true,
            protective_stop_price: None,
            protective_take_profit_price: None,
            allow_overnight: true,
            entry_after: None,
            entry_before: None,
            force_exit: None,
            max_position_size: None,
            snapshot: Value::Null,
            sources: BTreeMap::new(),
            unresolved: Vec::new(),
        }
    }
}

fn minutes(raw: Option<&str>) -> Result<Option<u32>, String> {
    let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(None);
    };
    let digits = raw.trim().replace(':', "");
    if digits.len() == 4 && digits.is_ascii() {
        if let (Ok(h), Ok(m)) = (digits[..2].parse::<u32>(), digits[2..].parse::<u32>()) {
            if h < 24 && m < 60 {
                return Ok(Some(h * 60 + m));
            }
        }
    }
    Err(format!("invalid HHMM: {raw}"))
}

impl JobRiskPolicy {
    /// Preserve field presence: omitted enabled/percent inherit; false/zero override.
    pub fn apply(&self, doc: &KisStrategy) -> Result<KisStrategy, String> {
        let Some(request) = &self.risk else {
            return Ok(doc.clone());
        };
        let mut document = serde_json::to_value(doc).map_err(|e| e.to_string())?;
        let mut risk = document
            .get("risk")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (key, value) in request {
            if let (Some(current), Some(patch)) = (
                risk.get_mut(key).and_then(Value::as_object_mut),
                value.as_object(),
            ) {
                current.extend(patch.clone());
            } else {
                risk.insert(key.clone(), value.clone());
            }
        }
        document["risk"] = Value::Object(risk);
        // Use the canonical parser so request keys/types cannot bypass the YAML contract.
        crate::parser::parse_yaml_str(&serde_yaml::to_string(&document).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }
}

impl EffectiveRiskPolicy {
    pub fn resolve(doc: &KisStrategy, job: &JobRiskPolicy) -> Self {
        let doc = match job.apply(doc) {
            Ok(doc) => doc,
            Err(reason) => {
                return Self {
                    unresolved: vec![reason],
                    ..Self::default()
                }
            }
        };
        let risk = doc.risk.clone().unwrap_or_default();
        let window = doc.watch_bot.as_ref().and_then(|w| w.time_window.as_ref());
        let entry = risk
            .entry_window
            .as_ref()
            .filter(|x| x.enabled == Some(true));
        let stop = risk.time_stop.as_ref().filter(|x| x.enabled == Some(true));
        let mut out = Self {
            auto_sell: job.auto_sell.unwrap_or(true),
            protective_stop_price: job.protective_stop_price,
            protective_take_profit_price: job.protective_take_profit_price,
            allow_overnight: true,
            snapshot: serde_json::to_value(&risk).unwrap(),
            ..Self::default()
        };
        for (key, value) in out.snapshot.as_object().unwrap() {
            out.sources.insert(format!("risk.{key}"), "risk".into());
            if let Some(fields) = value.as_object() {
                for field in fields.keys() {
                    out.sources
                        .insert(format!("risk.{key}.{field}"), "risk".into());
                }
            }
        }
        let mut choose = |name: &str,
                          request: Option<Value>,
                          risk_value: Option<Value>,
                          watch_value: Option<Value>| {
            let (value, source) = if request.is_some() {
                (request, "request")
            } else if risk_value.is_some()
                && job.risk.as_ref().is_some_and(|r| {
                    let (block, field) = match name {
                        "force_exit_at_hhmm" => ("time_stop", "force_exit_at_hhmm"),
                        "entry_allowed_after_hhmm" => ("entry_window", "allow_entry_after_hhmm"),
                        "entry_allowed_before_hhmm" => ("entry_window", "allow_entry_before_hhmm"),
                        _ => ("entry_window", "allow_overnight"),
                    };
                    r.get(block).and_then(|v| v.get(field)).is_some()
                })
            {
                (risk_value, "request")
            } else if risk_value.is_some() && watch_value.is_some() && risk_value != watch_value {
                out.unresolved
                    .push(format!("{name}: risk/watch_bot defaults conflict"));
                (None, "unresolved")
            } else if risk_value.is_some() {
                (risk_value, "risk")
            } else {
                (watch_value, "watch_bot")
            };
            if value.is_some() {
                out.sources.insert(name.into(), source.into());
            }
            value
        };
        let after = choose(
            "entry_allowed_after_hhmm",
            job.entry_allowed_after_hhmm.clone().map(Value::String),
            entry
                .and_then(|x| x.allow_entry_after_hhmm.clone())
                .map(Value::String),
            window
                .and_then(|x| x.allow_entry_after_hhmm.clone())
                .map(Value::String),
        );
        let before = choose(
            "entry_allowed_before_hhmm",
            job.entry_allowed_before_hhmm.clone().map(Value::String),
            entry
                .and_then(|x| x.allow_entry_before_hhmm.clone())
                .map(Value::String),
            window
                .and_then(|x| x.allow_entry_before_hhmm.clone())
                .map(Value::String),
        );
        let force = choose(
            "force_exit_at_hhmm",
            job.force_exit_at_hhmm.clone().map(Value::String),
            stop.and_then(|x| x.force_exit_at_hhmm.clone())
                .map(Value::String),
            window
                .and_then(|x| x.force_exit_at_hhmm.clone())
                .map(Value::String),
        );
        let overnight = choose(
            "allow_overnight",
            job.allow_overnight.map(Value::Bool),
            entry.and_then(|x| x.allow_overnight).map(Value::Bool),
            window.and_then(|x| x.allow_overnight).map(Value::Bool),
        );
        out.allow_overnight = overnight.and_then(|x| x.as_bool()).unwrap_or(true);
        for (raw, target) in [
            (after, &mut out.entry_after),
            (before, &mut out.entry_before),
            (force, &mut out.force_exit),
        ] {
            match minutes(raw.as_ref().and_then(Value::as_str)) {
                Ok(value) => *target = value,
                Err(reason) => out.unresolved.push(reason),
            }
        }
        out.max_position_size = risk.max_position_size;
        if out
            .max_position_size
            .is_some_and(|x| !x.is_finite() || !(0.0..=1.0).contains(&x))
        {
            out.unresolved
                .push("risk.max_position_size must be within 0..=1".into());
        }
        // R2 계약 확장은 R3/R5a 실행 구현 전까지 조용히 무시되지 않도록 fail-closed 한다.
        for (name, on) in [
            ("max_open_positions", risk.max_open_positions.is_some()),
            ("daily_loss_limit_pct", risk.daily_loss_limit_pct.is_some()),
            ("max_drawdown_limit_pct", risk.max_drawdown_limit_pct.is_some()),
            ("min_cash_reserve_pct", risk.min_cash_reserve_pct.is_some()),
            ("volatility_target", risk.volatility_target.as_ref().is_some_and(|v| v.enabled)),
        ] {
            if on {
                out.unresolved.push(format!(
                    "risk.{name}는 아직 실행을 지원하지 않습니다(R3/R5a 구현 전)"
                ));
            }
        }
        if let Some(request) = &job.risk {
            for (key, value) in request {
                if let Some(fields) = value.as_object() {
                    out.sources
                        .insert(format!("risk.{key}"), "request_overlay".into());
                    for field in fields.keys() {
                        out.sources
                            .insert(format!("risk.{key}.{field}"), "request".into());
                    }
                } else {
                    out.sources.insert(format!("risk.{key}"), "request".into());
                }
            }
        }
        out
    }

    pub fn validate(&self, intraday: bool) -> Result<(), String> {
        if !self.unresolved.is_empty() {
            return Err(format!(
                "RISK_POLICY_UNRESOLVED: {}",
                self.unresolved.join("; ")
            ));
        }
        self.validate_policy_rules(intraday)
    }

    /// Policy-rule checks that do not depend on `unresolved` (shared by every validation path).
    pub fn validate_policy_rules(&self, intraday: bool) -> Result<(), String> {
        if !self.allow_overnight && self.force_exit.is_none() {
            return Err(
                "RISK_POLICY_UNRESOLVED: 오버나이트 금지(allow_overnight=false)를 쓰려면 장 마감 전 강제 청산 시각(force_exit_at_hhmm)을 함께 지정해야 합니다 — force_exit_at_hhmm(예: 국장 15:20, 미장 15:50)을 설정하거나 allow_overnight를 true로 변경하세요"
                    .into(),
            );
        }
        if !intraday && self.needs_clock() {
            return Err(
                "RISK_POLICY_UNRESOLVED: time policy requires intraday market wall-clock bars"
                    .into(),
            );
        }
        Ok(())
    }

    pub fn needs_clock(&self) -> bool {
        self.entry_after.is_some() || self.entry_before.is_some()
            || (!self.allow_overnight && self.force_exit.is_some())
    }

    /// WTS protection pass precedes the ordinary graph pass, independently of auto_sell.
    /// Historical callers supply only the current completed bar's close and session clock.
    pub fn priority_exit(&self, quantity: i64, price: f64, minutes: Option<u32>) -> Option<&'static str> {
        if quantity <= 0 || !price.is_finite() || price <= 0.0 {
            return None;
        }
        if self.protective_stop_price.filter(|p| p.is_finite() && *p > 0.0).is_some_and(|p| price <= p) {
            return Some("보호 손절가 도달");
        }
        if self.protective_take_profit_price.filter(|p| p.is_finite() && *p > 0.0).is_some_and(|p| price >= p) {
            return Some("보호 익절가 도달");
        }
        if !self.allow_overnight && self.force_exit.zip(minutes).is_some_and(|(force, now)| now >= force) {
            return Some("FORCE_SELL");
        }
        None
    }

    pub fn entry_open(&self, minutes: u32) -> bool {
        self.entry_after.is_none_or(|x| minutes >= x)
            && self.entry_before.is_none_or(|x| minutes <= x)
    }
}

#[cfg(test)]
mod overnight_tests {
    use super::*;

    fn policy(allow_overnight: bool, force_exit: Option<u32>) -> EffectiveRiskPolicy {
        EffectiveRiskPolicy { allow_overnight, force_exit, ..EffectiveRiskPolicy::default() }
    }

    #[test]
    fn overnight_ban_without_force_exit_is_refused() {
        for intraday in [true, false] {
            let err = policy(false, None).validate(intraday).unwrap_err();
            assert!(err.contains("RISK_POLICY_UNRESOLVED"), "{err}");
            assert!(err.contains("force_exit_at_hhmm"), "{err}");
        }
    }

    #[test]
    fn overnight_ban_with_force_exit_or_overnight_allowed_passes() {
        assert!(policy(false, Some(15 * 60 + 20)).validate(true).is_ok());
        assert!(policy(true, None).validate(true).is_ok());
    }

    #[test]
    fn s2_risk_extensions_resolve_without_refusal() {
        let base = "version: \"1.2\"\nmetadata: {name: t}\nstrategy:\n  id: t\n  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]\n  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}\n  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}\nrisk:\n";
        for body in [
            "  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: 2}\n",
            "  time_stop: {enabled: false, max_bars: 5}\n",
            "  reentry_cooldown: {enabled: true, bars: 2}\n",
            "  max_scale_in_count: 1\n",
        ] {
            let doc = crate::parser::parse_yaml_str(&format!("{base}{body}")).unwrap();
            let policy = EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default());
            assert!(policy.unresolved.is_empty(), "{body}: {:?}", policy.unresolved);
            policy.validate(true).unwrap_or_else(|e| panic!("{body}: {e}"));
        }
        // allow_overnight=false alone is still refused (no force-exit anchor).
        let overnight = crate::parser::parse_yaml_str(&format!("{base}  max_scale_in_count: 1\nwatch_bot:\n  time_window: {{allow_overnight: false}}\n")).unwrap();
        let err = EffectiveRiskPolicy::resolve(&overnight, &JobRiskPolicy::default()).validate(true).unwrap_err();
        assert!(err.contains("RISK_POLICY_UNRESOLVED") && err.contains("force_exit_at_hhmm"), "{err}");
        let plain = crate::parser::parse_yaml_str(&format!("{base}  stop_loss: {{enabled: true, percent: 3}}\n")).unwrap();
        assert!(EffectiveRiskPolicy::resolve(&plain, &JobRiskPolicy::default()).validate(true).is_ok());
    }

    #[test]
    fn r2_portfolio_risk_fails_closed_until_r3_r5a() {
        let base = "version: \"1.2\"\nmetadata: {name: t}\nstrategy:\n  id: t\n  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]\n  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}\n  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}\n";
        for risk in [
            "  max_open_positions: 2\n",
            "  daily_loss_limit_pct: 2\n",
            "  max_drawdown_limit_pct: 10\n",
            "  min_cash_reserve_pct: 5\n",
            "  volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 20, max_scale: 1}\n",
        ] {
            let doc = crate::parser::parse_yaml_str(&format!("{base}risk:\n{risk}")).unwrap();
            let err = EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default()).validate(true).unwrap_err();
            assert!(err.contains("RISK_POLICY_UNRESOLVED") && err.contains("R3/R5a"), "{risk}: {err}");
            let err = crate::graph_runtime::model::collect_strategy_risk_settings(&doc).map(|_| ()).unwrap_err();
            assert!(err.starts_with("RISK_R2_EXECUTION_UNSUPPORTED: risk."), "{risk}: {err}");
        }
        let sizing = crate::parser::parse_yaml_str(&format!("{base}  position_sizing: {{basis: atr_risk, value: 1, atr_period: 14, atr_multiplier: 2}}\n")).unwrap();
        let err = crate::graph_runtime::model::validate_position_sizing(&sizing).unwrap_err();
        assert!(err.starts_with("POSITION_SIZING_R2_EXECUTION_UNSUPPORTED"), "{err}");
        // 꺼진 변동성 목표와 기존 위험·사이징은 영향이 없다.
        let off = crate::parser::parse_yaml_str(&format!("{base}  position_sizing: {{basis: equity_pct, value: 10}}\nrisk:\n  volatility_target: {{enabled: false}}\n  stop_loss: {{enabled: true, percent: 3}}\n")).unwrap();
        assert!(EffectiveRiskPolicy::resolve(&off, &JobRiskPolicy::default()).validate(true).is_ok());
        assert!(crate::graph_runtime::model::collect_strategy_risk_settings(&off).is_ok());
        assert!(crate::graph_runtime::model::validate_position_sizing(&off).is_ok());
    }

    #[test]
    fn builtin_surge_templates_pass_validation() {
        for name in ["surge_breakout_breakeven_1m", "surge_breakout_trailing_1m"] {
            let path = format!(
                "{}/../backtester/templates/{name}.kis.yaml",
                env!("CARGO_MANIFEST_DIR")
            );
            let raw = std::fs::read_to_string(&path).unwrap();
            let doc = crate::parser::parse_yaml_str(&raw).unwrap();
            let policy = EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default());
            assert_eq!(policy.force_exit, Some(15 * 60 + 20), "{name}");
            policy.validate(true).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
