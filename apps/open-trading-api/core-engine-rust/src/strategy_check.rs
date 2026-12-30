//! Strict document storage checks and the actual replay preflight, without I/O.
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::LazyLock};

static SCHEMA: LazyLock<jsonschema::JSONSchema> = LazyLock::new(|| {
    let schema: Value = serde_json::from_str(include_str!("generated/strategy-schema.json")).expect("bundled schema");
    jsonschema::JSONSchema::options().with_draft(jsonschema::Draft::Draft202012)
        .compile(&schema).expect("canonical schema compiles")
});

// Canonical normalization owns risk/state first-error ordering. Structural
// checks run before it; the full schema is checked after those ordered rules.
pub(crate) fn validate_schema(value: &serde_yaml::Value, structural: bool) -> Result<(), String> {
    let document = serde_json::to_value(value).map_err(|e| format!("DOCUMENT_SCHEMA_INVALID: document: {e}"))?;
    if let Err(errors) = SCHEMA.validate(&document) {
        for error in errors {
            let pointer = error.instance_path.to_string();
            if structural && (pointer.starts_with("/risk") || pointer.ends_with("/scope") || pointer.ends_with("/write_mode")) { continue; }
            let path = if pointer.is_empty() { "document".into() } else { pointer.trim_start_matches('/').replace('/', ".") };
            return Err(format!("DOCUMENT_SCHEMA_INVALID: {path}: {error}"));
        }
    }
    Ok(())
}

pub(crate) fn document(source: &str) -> Result<crate::parser::KisStrategy, String> {
    let mut raw: serde_yaml::Value = serde_yaml::from_str(source).map_err(|e| format!("YAML_INVALID: document: {e}"))?;
    if !raw.is_mapping() { return Err("DOCUMENT_SCHEMA_INVALID: document: expected mapping".into()); }
    let had_risk = raw.get("risk").is_some();
    crate::parser::normalization::normalize_document_strict(&mut raw)?;
    // The legacy cross-check borrows risk mutably and inserts null when absent.
    if !had_risk && raw["risk"].is_null() { raw.as_mapping_mut().unwrap().remove(serde_yaml::Value::String("risk".into())); }
    validate_schema(&raw, false)?;
    let doc = serde_yaml::from_value(raw).map_err(|e| format!("DOCUMENT_SCHEMA_INVALID: document: {e}"))?;
    // Document defaults/references are checked without resolving an execution plan
    // (in particular without the target's daily-period or indicator support cap).
    crate::param_resolution::resolve(&doc, &BTreeMap::new())?;
    Ok(doc)
}

pub(crate) fn error_detail(message: &str) -> Value {
    let (code, detail) = message.split_once(": ").unwrap_or(("EXECUTION_UNSUPPORTED",message));
    let path = detail.split(": ").next().unwrap_or("document").split('=').next().unwrap_or("document");
    json!({"code":code,"path":path,"message":message})
}

fn wts_issue(message: &str) -> Value {
    let (code, rest) = message.split_once(": ").unwrap_or(("", message));
    let coded = !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    if !coded { return json!({"code":"WTS_BLOCKED","path":"strategy","message":message}); }
    let path = rest.split(": ").next().filter(|p| !p.contains(' ')).unwrap_or("strategy");
    json!({"code":code,"path":path,"message":message})
}

/// Pre-check of what the WTS watch bot would refuse for this document, built from the same
/// pieces it uses (risk policy, `build_plan_from_strategy`, minute reproducibility with
/// `Unconfirmed` refused). `contracts/strategy/fixtures/wts-compatibility-cases.json` pins it
/// against the WTS repository's real code.
pub(crate) fn wts_compatibility(doc: &crate::parser::KisStrategy, context: &Value) -> Value {
    let declared = doc.watch_bot.as_ref().and_then(|w| w.signal_timeframe.as_deref()).map(str::trim).filter(|t| !t.is_empty());
    let interval = declared
        .or_else(|| context["interval"].as_str().map(str::trim).filter(|t| !t.is_empty()))
        .unwrap_or("1d").to_string();
    let market = context["market"].as_str().map(str::trim).filter(|m| !m.is_empty()).unwrap_or("kr").to_ascii_lowercase();
    let mut blockers: Vec<Value> = Vec::new();
    let mut warnings: Vec<Value> = Vec::new();
    if declared.is_none() {
        warnings.push(json!({"code":"WTS_SIGNAL_TIMEFRAME_UNSPECIFIED","path":"watch_bot.signal_timeframe",
            "message":format!("watch_bot.signal_timeframe이 없어 {interval} 기준으로 판정했습니다. WTS 워치봇에서 신호 주기를 지정하세요.")}));
    }
    let policy = crate::graph_runtime::risk_policy::EffectiveRiskPolicy::resolve(doc, &Default::default());
    for message in &policy.unresolved { blockers.push(wts_issue(&if message.starts_with("RISK_POLICY_UNRESOLVED") { message.clone() } else { format!("RISK_POLICY_UNRESOLVED: {message}") })); }
    if blockers.is_empty() {
        if let Err(error) = policy.validate(true) { blockers.push(wts_issue(&error)); }
    }
    if blockers.is_empty() {
        let overrides = BTreeMap::new();
        let built = crate::graph_runtime::model::build_plan_from_strategy(doc, &overrides).and_then(|plan| match plan {
            Some(plan) => Ok((None, Some(plan))),
            None => {
                crate::strategy::ensure_strategy_runtime_supported(doc)?;
                Ok((Some(crate::strategy::conditions_from_strategy_with_params(doc, &overrides)?), None))
            }
        });
        match built {
            Err(error) => blockers.push(wts_issue(&error)),
            Ok((legacy, plan)) => {
                let (buy, sell) = legacy.unwrap_or((None, None));
                if let Err(error) = crate::c1_preparation::preparation::validate_minute_reproducibility_wts(&interval, &market, None, [buy.as_ref(), sell.as_ref()], plan.as_ref()) {
                    blockers.push(wts_issue(&error));
                }
                if let Some(plan) = &plan {
                    if market == "us" && crate::graph_runtime::model::plan_uses_investor_flow(plan) {
                        blockers.push(wts_issue(crate::graph_runtime::model::INVESTOR_FLOW_MARKET_UNSUPPORTED));
                    }
                    if let Err(error) = crate::graph_runtime::model::validate_daily_moving_average_periods(plan, &interval) {
                        warnings.push(wts_issue(&error));
                    }
                }
            }
        }
    }
    let status = if !blockers.is_empty() { "incompatible" } else if !warnings.is_empty() { "warning" } else { "compatible" };
    json!({"status":status,"signal_timeframe":interval,"blockers":blockers,"warnings":warnings})
}

#[derive(Deserialize)]
pub(crate) struct CheckRequest {
    yaml: String,
    #[serde(default)]
    validation_mode: String,
    #[serde(default)]
    context: Value,
}
#[derive(Deserialize)]
struct ExecutionContext {
    interval: String,
    market: String,
    symbols: Vec<String>,
    venue: String,
    start_date: String,
    end_date: String,
    #[serde(default, alias="param_overrides")]
    params: BTreeMap<String, Value>,
    #[serde(flatten)]
    job: crate::graph_runtime::risk_policy::JobRiskPolicy,
}

pub(crate) fn check(body: CheckRequest) -> Value {
    check_with_data_root(body, None)
}

/// Same check as [`check`]; when `data_root` is available it also verifies KIS
/// investor-flow coverage for the requested window before claiming support.
pub(crate) fn check_with_data_root(body: CheckRequest, data_root: Option<&str>) -> Value {
    let doc = match document(&body.yaml) {
        Ok(doc) => doc,
        Err(error) => return json!({"document":{"valid":false,"first_error":error_detail(&error)}}),
    };
    let mut result = json!({"document":{"valid":true}, "wts_compatibility": wts_compatibility(&doc, &body.context)});
    if body.validation_mode != "execution" { return result; }
    let required = ["interval","market","symbols","session","venue","start_date","end_date"];
    let us_minutes = body.context["market"].as_str().is_some_and(|market| market.eq_ignore_ascii_case("us"))
        && body.context["interval"].as_str()
            .and_then(|interval| crate::backtester::CandleInterval::parse(interval).ok())
            .is_some_and(crate::backtester::CandleInterval::is_intraday);
    let missing = required.iter().any(|key| match body.context.get(key) {
        None | Some(Value::Null) if *key == "session" && us_minutes => false,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(items)) => items.is_empty(), _ => true,
    });
    if missing { result["execution"] = json!({"target":"rust","status":"needs_context"}); return result; }
    let prepared = serde_json::from_value::<ExecutionContext>(body.context)
        .map_err(|e| format!("EXECUTION_CONTEXT_INVALID: context: {e}"))
        .and_then(|ctx| {
            crate::backtest_api::prepare_risk_strategy(&doc,&ctx.params,&ctx.interval,&ctx.job,&ctx.market)
                .map(|prepared| (ctx, prepared))
        });
    result["execution"] = match prepared {
        Err(error) => json!({"target":"rust","status":"unsupported","first_error":error_detail(&error)}),
        Ok((ctx, prepared)) => match flow_coverage_warnings(data_root, &ctx, prepared.2.as_ref()) {
            Err(message) => json!({"target":"rust","status":"unsupported","first_error":error_detail(&message)}),
            Ok(warnings) => {
                let mut execution = json!({"target":"rust","status":"supported"});
                if !warnings.is_empty() { execution["warnings"] = json!(warnings); }
                execution
            }
        },
    };
    result
}

/// KR investor-flow strategies need the KIS store to cover at least part of the
/// requested window; partial coverage is reported as a warning, not a refusal.
fn flow_coverage_warnings(
    data_root: Option<&str>,
    ctx: &ExecutionContext,
    plan: Option<&crate::graph_runtime::model::RuntimeGraphPlan>,
) -> Result<Vec<String>, String> {
    let Some(root) = data_root else { return Ok(Vec::new()) };
    if ctx.market.eq_ignore_ascii_case("us")
        || !plan.is_some_and(crate::graph_runtime::model::plan_uses_investor_flow)
    {
        return Ok(Vec::new());
    }
    let mut warnings = Vec::new();
    for symbol in &ctx.symbols {
        let coverage = crate::investor_flow_store::validate_kis_flow_coverage(
            root, &ctx.venue, symbol, &ctx.start_date, &ctx.end_date,
        )?;
        if let Some(warning) = coverage.warning { warnings.push(warning); }
    }
    Ok(warnings)
}

#[cfg(test)]
impl CheckRequest {
    pub(crate) fn for_test(yaml: &str) -> Self {
        CheckRequest { yaml: yaml.into(), validation_mode: "execution".into(), context: json!({"market":"kr","interval":"1m","symbols":["005930"],"session":"J","venue":"krx","start_date":"2026-01-01","end_date":"2026-02-01"}) }
    }
}

pub(crate) async fn handler(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::EngineState>>,
    Json(body): Json<CheckRequest>,
) -> Json<Value> {
    Json(check_with_data_root(body, Some(&state.data_root)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = "metadata: {name: Example}\nstrategy: {id: example, entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 0}]}}";
    fn request(source: &str) -> CheckRequest { CheckRequest { yaml:source.into(), validation_mode:"execution".into(), context:json!({"market":"kr","interval":"1m","symbols":["005930"],"session":"J","venue":"krx","start_date":"2026-01-01","end_date":"2026-02-01"}) } }
    #[test]
    fn strict_first_error_and_structure() {
        let source = format!("version: '9'\n{SOURCE}\nrisk: {{adaptive_exit: {{enabled: false}}}}");
        assert_eq!(check(request(&source))["document"]["first_error"]["code"], "SCHEMA_VERSION_UNSUPPORTED");
        let source = source.replace("'9'", "'1.2'");
        assert_eq!(check(request(&source))["document"]["first_error"]["code"], "RISK_LEGACY_KEY_REMOVED");
        let source = SOURCE.replace("name: Example", "name: [wrong]");
        assert_eq!(check(request(&source))["document"]["first_error"]["path"], "metadata.name");
    }
    #[test]
    fn legacy_warning_is_not_execution_support() {
        let source = SOURCE.replace("entry:", "indicators: [{id: made_up_indicator, alias: mystery}], entry:");
        let parsed = crate::parser::parse_yaml_str(&source).unwrap();
        assert!(crate::parser::validate(&parsed).valid);
        assert!(!crate::parser::validate(&parsed).warnings.is_empty());
        let result = check(request(&source));
        assert_eq!(result["document"]["valid"], true, "{result}");
        assert_eq!(result["execution"]["status"], "unsupported");
        assert_eq!(result["execution"]["first_error"]["code"], "INDICATOR_UNSUPPORTED");
    }
    #[test]
    fn order_window_is_optional_only_for_us_minute_preflight() {
        let mut input = request(SOURCE);
        input.context["market"] = json!("us");
        input.context["venue"] = json!("us");
        input.context["symbols"] = json!(["AAPL"]);
        input.context["interval"] = json!("240m");
        input.context.as_object_mut().unwrap().remove("session");
        assert_eq!(check(input)["execution"]["status"], "supported");

        let mut periods = request(SOURCE);
        periods.context["market"] = json!("us");
        periods.context["interval"] = json!("1d");
        periods.context["session"] = Value::Null;
        assert_eq!(check(periods)["execution"]["status"], "needs_context");
    }

    const WTS_CASES: &str = include_str!("../../../../contracts/strategy/fixtures/wts-compatibility-cases.json");

    #[test]
    fn wts_compatibility_matches_every_shared_fixture_case() {
        let fixture: Value = serde_json::from_str(WTS_CASES).unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() >= 10, "fixture must keep its measured breadth");
        let mut failures = Vec::new();
        for case in cases {
            let id = case["id"].as_str().unwrap();
            let mut input = request(case["yaml"].as_str().unwrap());
            input.validation_mode = String::new();
            input.context = json!({"market": case["market"]});
            let result = check(input);
            if case["expected_status"] == "document_invalid" {
                // Rejected by the strict document check before any WTS verdict exists.
                if result["document"]["valid"] != false || result["document"]["first_error"]["code"] != case["expected_code"] || result.get("wts_compatibility").is_some() {
                    failures.push(format!("{id}: want document_invalid/{} got {result}", case["expected_code"]));
                }
                continue;
            }
            let wts = &result["wts_compatibility"];
            let status = wts["status"].as_str().unwrap_or("missing");
            let issues = if status == "incompatible" { &wts["blockers"] } else { &wts["warnings"] };
            let code = issues.as_array().and_then(|list| list.first()).and_then(|issue| issue["code"].as_str()).unwrap_or("");
            if status != case["expected_status"] || code != case["expected_code"].as_str().unwrap() || wts["signal_timeframe"] != case["signal_timeframe"] {
                failures.push(format!("{id}: got {status}/{code}/{} want {}/{}/{} :: {wts} :: {}", wts["signal_timeframe"], case["expected_status"], case["expected_code"], case["signal_timeframe"], result["document"]));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    #[test]
    fn wts_compatibility_is_omitted_for_invalid_documents_and_unaffected_by_execution_context() {
        let invalid = check(request("metadata: {name: [wrong]}"));
        assert!(invalid.get("wts_compatibility").is_none(), "{invalid}");
        let valid = check(request(SOURCE));
        assert_eq!(valid["wts_compatibility"]["signal_timeframe"], "1m", "context interval is the fallback");
        assert_eq!(valid["wts_compatibility"]["warnings"][0]["code"], "WTS_SIGNAL_TIMEFRAME_UNSPECIFIED");
        assert_eq!(valid["execution"]["status"], "supported");
    }

    #[test]
    fn graph_and_risk_use_actual_rust_preflight() {
        let source = SOURCE.replace("entry:", "builder_mode: algorithm_graph, graph: {entrypoints: [{id: start, trigger: bar_close}], nodes: [{id: start, kind: trigger, data: {trigger: bar_close}}], edges: []}, entry:");
        let source = format!("{source}\nrisk: {{profit_protect: {{enabled: true, activation_profit_pct: 5, protect_profit_pct: 2}}}}");
        let result = check(request(&source));
        assert_eq!(result["document"]["valid"], true, "{result}");
        assert_eq!(result["execution"]["status"], "supported", "{result}");
        let mut missing = request(&source); missing.context = json!({});
        assert_eq!(check(missing)["execution"]["status"], "needs_context");
    }

    #[test]
    fn r4_empty_exit_conditions_and_time_stop_else_if_pass_check() {
        let empty_exit = r#"
version: "1.2"
metadata: { name: "20일 최고가 돌파" }
strategy:
  id: volatility_trailing_test
  builder_mode: stage_builder
  indicators:
    - { id: highest, alias: hh20, params: { period: 20, source: high } }
  entry:
    logic: AND
    conditions:
      - { indicator: close, operator: greater_than, compare_to: hh20 }
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss: { enabled: true, percent: 5 }
  trailing_stop: { enabled: true, percent: 8 }
"#;
        let res = check(request(empty_exit));
        assert_eq!(res["document"]["valid"], true, "{res}");
        assert_eq!(res["execution"]["status"], "supported", "{res}");

        for (label, ts_risk, node_data) in [
            ("max_bars", "time_stop: { enabled: true, max_bars: 5 }", "{ rule: time_stop, max_bars: 5 }"),
            ("max_days", "time_stop: { enabled: true, max_days: 3 }", "{ rule: time_stop }"),
        ] {
            let graph_yaml = format!(
                r#"
version: "1.2"
metadata: {{ name: "time_stop_{label}" }}
strategy:
  id: time_stop_{label}
  builder_mode: algorithm_graph
  entry:
    logic: AND
    conditions:
      - {{ indicator: close, operator: greater_than, value: 100 }}
  exit:
    logic: OR
    conditions: []
  graph:
    entry_trigger: bar_close
    entrypoints: [{{ id: trigger_bar_close, trigger: bar_close }}]
    nodes:
      - {{ id: trigger_bar_close, kind: trigger, data: {{ mode: trigger, trigger: bar_close }} }}
      - {{ id: entry_position_gate, kind: condition, data: {{ mode: expression, expression: 'state.position_state == "flat"' }} }}
      - {{ id: condition_entry_group, kind: condition, data: {{ mode: logic_group, logic: AND, condition_count: 1 }} }}
      - {{ id: entry_condition_1, kind: condition, data: {{ mode: condition, left_type: price, left_price_field: close, operator: greater_than, right_type: value, right_value: 100 }} }}
      - {{ id: action_buy, kind: action, data: {{ mode: action, action: buy }} }}
      - {{ id: else_cond_entry_b1, kind: condition, data: {{ mode: expression, expression: 'close > 200' }} }}
      - {{ id: else_act_entry_b1, kind: action, data: {{ mode: action, action: buy }} }}
      - {{ id: trading_window, kind: flow, data: {{ flow: trading_window }} }}
      - {{ id: risk_time_stop, kind: risk, data: {node_data} }}
      - {{ id: action_sell, kind: action, data: {{ mode: action, action: sell }} }}
    edges:
      - {{ id: e1, source: trigger_bar_close, target: entry_position_gate, branch: default }}
      - {{ id: e2, source: entry_position_gate, target: entry_condition_1, branch: "true" }}
      - {{ id: e3, source: entry_condition_1, target: condition_entry_group, branch: default }}
      - {{ id: e4, source: condition_entry_group, target: action_buy, branch: "true" }}
      - {{ id: e5, source: condition_entry_group, target: else_cond_entry_b1, branch: "false" }}
      - {{ id: e6, source: else_cond_entry_b1, target: else_act_entry_b1, branch: "true" }}
      - {{ id: e7, source: trigger_bar_close, target: trading_window, branch: default }}
      - {{ id: e8, source: trading_window, target: risk_time_stop, branch: "true" }}
      - {{ id: e9, source: risk_time_stop, target: action_sell, branch: "true" }}
risk:
  {ts_risk}
"#
            );
            let res = check(request(&graph_yaml));
            assert_eq!(res["document"]["valid"], true, "{label}: {res}");
            assert_eq!(res["execution"]["status"], "supported", "{label}: {res}");
        }
    }
}

#[cfg(test)]
mod investor_flow_and_fundamental_tests {
    use super::*;
    const FLOW: &str = "version: '1.1'\nmetadata: {name: flow}\nstrategy: {id: flow, builder_mode: stage_builder, indicators: [{id: foreign_net_buy, alias: flow, params: {period: 1}}], entry: {logic: AND, conditions: [{indicator: flow, operator: greater_than, value: 0}]}, exit: {logic: OR, conditions: [{indicator: close, operator: less_than, value: 0}]}}";
    const FUND: &str = "version: '1.1'\nmetadata: {name: fund}\nstrategy: {id: fund, entry: {logic: AND, conditions: [{indicator: fund.per, operator: less_than, value: 15}]}, exit: {logic: OR, conditions: [{indicator: close, operator: less_than, value: 0}]}}";
    fn request(source: &str, market: &str, interval: &str) -> CheckRequest {
        let venue = if market == "us" { "us" } else { "krx" };
        CheckRequest { yaml: source.into(), validation_mode: "execution".into(), context: json!({"market": market, "interval": interval, "symbols": ["005930"], "session": "J", "venue": venue, "start_date": "2026-01-01", "end_date": "2026-02-01"}) }
    }
    #[test]
    fn kr_flow_preflight_refuses_a_window_with_zero_covered_days() {
        let dir = crate::test_temp::TestTempDir::new("sc-flow-coverage");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let store = root.join("investor-flow-store/kis/krx");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("005930.json"), json!({"source":"kis","tr":"FHPTJ04160001",
            "cutover_date":"20260601","amount_unit":"million_KRW_documented_unverified",
            "quantity_unit":"shares","equivalence_verified":false,
            "rows":{"20261211":{"stck_bsop_date":"20261211","frgn_ntby_tr_pbmn":"100"},
                    "20261212":{"stck_bsop_date":"20261212","frgn_ntby_tr_pbmn":"120"}}})
            .to_string()).unwrap();
        let checked = check_with_data_root(request(FLOW, "kr", "1d"), Some(root.to_str().unwrap()));
        assert_eq!(checked["execution"]["status"], "unsupported", "{checked}");
        assert_eq!(checked["execution"]["first_error"]["code"], "INVESTOR_FLOW_UNAVAILABLE", "{checked}");
        let message = checked["execution"]["first_error"]["message"].as_str().unwrap();
        assert!(message.contains("요청 기간 2026-01-01~2026-02-01"), "{message}");
        assert!(message.contains("확보 기간: 2026-12-11~2026-12-12"), "{message}");
    }

    #[test]
    fn kr_flow_preflight_warns_when_the_window_is_partially_covered() {
        let dir = crate::test_temp::TestTempDir::new("sc-flow-partial");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let store = root.join("investor-flow-store/kis/krx");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("005930.json"), json!({"source":"kis","tr":"FHPTJ04160001",
            "cutover_date":"20260601","amount_unit":"million_KRW_documented_unverified",
            "quantity_unit":"shares","equivalence_verified":false,
            "rows":{"20260102":{"stck_bsop_date":"20260102","frgn_ntby_tr_pbmn":"100"}}})
            .to_string()).unwrap();
        let checked = check_with_data_root(request(FLOW, "kr", "1d"), Some(root.to_str().unwrap()));
        assert_eq!(checked["execution"]["status"], "supported", "{checked}");
        let warnings = checked["execution"]["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{checked}");
        assert!(warnings[0].as_str().unwrap().contains("일부만 포함"), "{checked}");
    }

    #[test]
    fn us_investor_flow_is_blocked_in_wts_compatibility_and_execution() {
        let us = check(request(FLOW, "us", "1d"));
        assert_eq!(us["wts_compatibility"]["status"], "incompatible", "{us}");
        assert_eq!(us["wts_compatibility"]["blockers"][0]["code"], "INVESTOR_FLOW_MARKET_UNSUPPORTED", "{us}");
        assert_eq!(us["execution"]["status"], "unsupported", "{us}");
        assert_eq!(us["execution"]["first_error"]["code"], "INVESTOR_FLOW_MARKET_UNSUPPORTED", "{us}");
        let kr = check(request(FLOW, "kr", "1d"));
        assert_eq!(kr["wts_compatibility"]["status"], "warning", "{kr}"); // only the unspecified-timeframe warning
        assert_eq!(kr["execution"]["status"], "supported", "{kr}");
    }
    #[test]
    fn fundamental_is_wts_compatible_but_historical_execution_is_refused() {
        let result = check(request(FUND, "kr", "1d"));
        assert_eq!(result["document"]["valid"], true, "{result}");
        assert_ne!(result["wts_compatibility"]["status"], "incompatible", "{result}");
        assert!(result["wts_compatibility"]["blockers"].as_array().unwrap().is_empty(), "{result}");
        assert_eq!(result["execution"]["status"], "unsupported", "{result}");
        assert_eq!(result["execution"]["first_error"]["code"], "HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE", "{result}");
    }

    #[test]
    fn r5_major2_hhmm_valid_omitted_and_invalid_rejected() {
        let base_prefix = r#"version: "1.2"
metadata:
  name: HHMM 테스트
strategy:
  id: hhmm_test
  builder_mode: stage_builder
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
"#;
        // 1) Omitted force_exit_at_hhmm with max_bars=5 passes
        let omitted = format!("{base_prefix}risk:\n  time_stop:\n    enabled: true\n    max_bars: 5\n");
        let r_omitted = check(request(&omitted, "kr", "1d"));
        assert_eq!(r_omitted["document"]["valid"], true, "omitted force_exit_at_hhmm: {r_omitted}");

        // 2) Normalized HH:MM ("15:15", "09:05", "15:00") passes
        let valid_hhmm = format!(
            "{base_prefix}risk:\n  time_stop:\n    enabled: true\n    max_bars: 5\n    force_exit_at_hhmm: \"15:15\"\n  entry_window:\n    enabled: true\n    allow_entry_after_hhmm: \"09:05\"\n    allow_entry_before_hhmm: \"15:00\"\n    allow_overnight: true\n"
        );
        let r_valid = check(request(&valid_hhmm, "kr", "1d"));
        assert_eq!(r_valid["document"]["valid"], true, "valid HH:MM: {r_valid}");

        // 3) Raw invalid "25:99", compact "1515", and empty "" are rejected by schema $defs/hhmm
        for bad in ["25:99", "1515", ""] {
            let bad_yaml = format!(
                "{base_prefix}risk:\n  time_stop:\n    enabled: true\n    force_exit_at_hhmm: \"{bad}\"\n"
            );
            let r_bad = check(request(&bad_yaml, "kr", "1d"));
            assert_eq!(r_bad["document"]["valid"], false, "expected rejection for {bad:?}: {r_bad}");
            let path = r_bad["document"]["first_error"]["path"].as_str().unwrap_or("");
            assert!(path.to_lowercase().contains("hhmm"), "expected hhmm path for {bad:?}, got {path:?}");
        }
    }
}
