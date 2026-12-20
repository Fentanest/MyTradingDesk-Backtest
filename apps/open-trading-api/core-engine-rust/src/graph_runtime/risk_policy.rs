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

/// 해석이 끝난 `risk.volatility_target`(켜진 경우만). 값 범위는 파서와 같은 규칙으로 다시 검사한다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct VolatilityTargetConfig {
    pub target_annual_pct: f64,
    pub lookback_bars: usize,
    pub max_scale: f64,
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
    /// R3 포트폴리오 위험 한도. 모두 미설정(`None`)이 기본이라 기존 전략은 그대로다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_open_positions: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_loss_limit_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_drawdown_limit_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_cash_reserve_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volatility_target: Option<VolatilityTargetConfig>,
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
            max_open_positions: None,
            daily_loss_limit_pct: None,
            max_drawdown_limit_pct: None,
            min_cash_reserve_pct: None,
            volatility_target: None,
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
        // R3: 포트폴리오 위험 한도. 파서가 거절한 범위 밖 값은 여기서도 다시 거절해(파서를 안 거친
        // 문서 포함) 조용히 무시되거나 다른 값으로 바뀌지 않게 한다.
        let ranged = |name: &str, value: Option<f64>, ok: fn(f64) -> bool, unresolved: &mut Vec<String>| {
            value.filter(|v| {
                let valid = v.is_finite() && ok(*v);
                if !valid {
                    unresolved.push(format!("risk.{name} is out of range"));
                }
                valid
            })
        };
        out.max_open_positions = risk
            .max_open_positions
            .filter(|n| {
                let valid = *n >= 1;
                if !valid {
                    out.unresolved.push("risk.max_open_positions must be an integer >= 1".into());
                }
                valid
            })
            .map(|n| n as usize);
        out.daily_loss_limit_pct = ranged("daily_loss_limit_pct", risk.daily_loss_limit_pct, |v| v > 0.0 && v <= 100.0, &mut out.unresolved);
        out.max_drawdown_limit_pct = ranged("max_drawdown_limit_pct", risk.max_drawdown_limit_pct, |v| v > 0.0 && v <= 100.0, &mut out.unresolved);
        out.min_cash_reserve_pct = ranged("min_cash_reserve_pct", risk.min_cash_reserve_pct, |v| (0.0..100.0).contains(&v), &mut out.unresolved);
        if let Some(target) = risk.volatility_target.as_ref().filter(|v| v.enabled) {
            let config = match (target.target_annual_pct, target.lookback_bars, target.max_scale) {
                (Some(pct), Some(lookback), Some(scale))
                    if pct.is_finite() && pct > 0.0 && lookback >= 3 && scale.is_finite() && scale > 0.0 =>
                {
                    Some(VolatilityTargetConfig { target_annual_pct: pct, lookback_bars: lookback as usize, max_scale: scale })
                }
                _ => None,
            };
            match config {
                Some(config) => out.volatility_target = Some(config),
                None => out.unresolved.push(
                    "risk.volatility_target requires target_annual_pct > 0, lookback_bars >= 3 and max_scale > 0".into(),
                ),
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

    /// 신규 포트폴리오 위험 한도(R3) 중 하나라도 켜져 있는가.
    pub fn has_portfolio_risk_limits(&self) -> bool {
        self.max_open_positions.is_some()
            || self.daily_loss_limit_pct.is_some()
            || self.max_drawdown_limit_pct.is_some()
            || self.min_cash_reserve_pct.is_some()
            || self.volatility_target.is_some()
    }

    pub fn needs_clock(&self) -> bool {
        self.entry_after.is_some()
            || self.entry_before.is_some()
            || self.force_exit.is_some()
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
        if self.force_exit.zip(minutes).is_some_and(|(force, now)| now >= force) {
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
    fn r3_portfolio_risk_loads_into_the_policy_and_the_plan_and_bad_values_stay_refused() {
        let base = "version: \"1.2\"\nmetadata: {name: t}\nstrategy:\n  id: t\n  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]\n  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}\n  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}\n";
        let all = "  max_open_positions: 2\n  daily_loss_limit_pct: 2\n  max_drawdown_limit_pct: 10\n  min_cash_reserve_pct: 10\n  volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 3, max_scale: 1}\n";
        let doc = crate::parser::parse_yaml_str(&format!("{base}risk:\n{all}")).unwrap();
        let policy = EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default());
        policy.validate(true).unwrap();
        assert_eq!(policy.max_open_positions, Some(2));
        assert_eq!(policy.daily_loss_limit_pct, Some(2.0));
        assert_eq!(policy.max_drawdown_limit_pct, Some(10.0));
        assert_eq!(policy.min_cash_reserve_pct, Some(10.0));
        assert_eq!(
            policy.volatility_target,
            Some(VolatilityTargetConfig { target_annual_pct: 15.0, lookback_bars: 3, max_scale: 1.0 })
        );
        assert!(policy.has_portfolio_risk_limits());
        // 실제 백테스트와 같은 준비 경로(정책을 풀어 계획에 싣는다)에서 위험 규칙 스위치가 켜진다.
        let (_, _, plan) = crate::backtest_api::prepare_risk_strategy(&doc, &BTreeMap::new(), "1d", &JobRiskPolicy::default(), "kr").unwrap();
        assert!(plan.unwrap().has_portfolio_risk_rules());
        // Each limit alone turns the portfolio-risk switch on.
        for one in all.lines() {
            let doc = crate::parser::parse_yaml_str(&format!("{base}risk:\n{one}\n")).unwrap();
            assert!(EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default()).has_portfolio_risk_limits(), "{one}");
        }
        // ATR sizing is a portfolio-risk rule too and reaches the plan as its own rule.
        let sizing = crate::parser::parse_yaml_str(&format!("{base}  position_sizing: {{basis: atr_risk, value: 1, atr_period: 14, atr_multiplier: 2}}\n")).unwrap();
        assert_eq!(
            crate::graph_runtime::model::validate_position_sizing(&sizing),
            Ok(Some(crate::graph_runtime::model::PositionSizingRule::AtrRisk { risk_pct: 1.0, atr_period: 14, atr_multiplier: 2.0 }))
        );
        // A document that skipped the parser is still refused (fail-closed, not silently ignored).
        let mut raw = crate::parser::parse_yaml_str(&format!("{base}risk:\n{all}")).unwrap();
        for tamper in [
            (|r: &mut crate::parser::Risk| r.max_open_positions = Some(0)) as fn(&mut crate::parser::Risk),
            |r| r.daily_loss_limit_pct = Some(f64::NAN),
            |r| r.max_drawdown_limit_pct = Some(101.0),
            |r| r.min_cash_reserve_pct = Some(100.0),
            |r| r.volatility_target.as_mut().unwrap().lookback_bars = Some(2),
        ] {
            let mut bad = raw.clone();
            tamper(bad.risk.as_mut().unwrap());
            let err = EffectiveRiskPolicy::resolve(&bad, &JobRiskPolicy::default()).validate(true).unwrap_err();
            assert!(err.contains("RISK_POLICY_UNRESOLVED"), "{err}");
        }
        raw.risk.as_mut().unwrap().volatility_target.as_mut().unwrap().enabled = false;
        assert!(EffectiveRiskPolicy::resolve(&raw, &JobRiskPolicy::default()).volatility_target.is_none());
        // 꺼진 변동성 목표와 기존 위험·사이징은 영향이 없다.
        let off = crate::parser::parse_yaml_str(&format!("{base}  position_sizing: {{basis: equity_pct, value: 10}}\nrisk:\n  volatility_target: {{enabled: false}}\n  stop_loss: {{enabled: true, percent: 3}}\n")).unwrap();
        assert!(!EffectiveRiskPolicy::resolve(&off, &JobRiskPolicy::default()).has_portfolio_risk_limits());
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

    #[test]
    fn time_stop_force_exit_alone_works_with_default_allow_overnight() {
        let yaml = r#"
metadata: {name: force-exit-only}
strategy:
  id: force-exit-only
  entry:
    conditions:
      - {indicator: close, operator: greater_than, value: 0}
risk:
  time_stop: {enabled: true, force_exit_at_hhmm: '15:20'}
"#;
        let doc = crate::parser::parse_yaml_str(yaml).unwrap();
        let resolved = EffectiveRiskPolicy::resolve(&doc, &JobRiskPolicy::default());
        assert!(resolved.allow_overnight);
        assert_eq!(resolved.force_exit, Some(15 * 60 + 20));
        assert!(resolved.needs_clock());
        assert!(resolved
            .validate(false)
            .unwrap_err()
            .contains("RISK_POLICY_UNRESOLVED"));
        assert!(resolved.validate(true).is_ok());
        assert_eq!(
            resolved.priority_exit(1, 100.0, Some(15 * 60 + 19)),
            None
        );
        assert_eq!(
            resolved.priority_exit(1, 100.0, Some(15 * 60 + 20)),
            Some("FORCE_SELL")
        );
        // Daily preparation refuses the same time-only strategy; intraday accepts it.
        assert!(crate::backtest_api::prepare_risk_strategy(
            &doc,
            &BTreeMap::new(),
            "1d",
            &JobRiskPolicy::default(),
            "kr"
        )
        .is_err());
        let (_, _, plan) = crate::backtest_api::prepare_risk_strategy(
            &doc,
            &BTreeMap::new(),
            "1m",
            &JobRiskPolicy::default(),
            "kr",
        )
        .unwrap();
        let plan = plan.unwrap();
        assert_eq!(plan.risk.policy.force_exit, Some(15 * 60 + 20));
        // Actual backtest: entry at 15:15, force exit only when 15:20 is reached.
        let start = chrono::DateTime::parse_from_rfc3339("2026-07-01T15:15:00+09:00")
            .unwrap()
            .timestamp();
        let candles: Vec<crate::candle::Candle> = (0..6)
            .map(|i| {
                let ts = start + i as i64 * 60;
                crate::candle::Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 1000.0)
            })
            .collect();
        let req = crate::backtester::RunRequest {
            krx_instruments: BTreeMap::from([(
                "fixture".to_string(),
                crate::backtester::krx_tick::KrxInstrument {
                    market: "KOSPI".into(),
                    product: "STOCK".into(),
                },
            )]),
            strategy_id: "force-exit-only".into(),
            symbols: vec!["fixture".into()],
            interval: "1m".into(),
            market: "kr".into(),
            session: Some("J".into()),
            venue: Some("krx".into()),
            start_date: "2026-07-01".into(),
            end_date: "2026-07-01".into(),
            initial_capital: 1_000_000.0,
            ..Default::default()
        };
        let result = crate::backtester::run(
            &req,
            &std::collections::HashMap::from([("fixture".to_string(), candles)]),
            None,
            None,
            Some(&plan),
            None,
        )
        .unwrap();
        let sells: Vec<_> = result
            .trades
            .iter()
            .filter(|trade| trade.direction == "Sell")
            .collect();
        assert_eq!(sells.len(), 1, "{:?}", result.trades);
        assert_eq!(sells[0].reason, "FORCE_SELL");
        assert_eq!(sells[0].time, "2026-07-01T15:20:00+09:00");
    }
}
