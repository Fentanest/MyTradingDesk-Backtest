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
    #[serde(default, alias="param_overrides")]
    params: BTreeMap<String, Value>,
    #[serde(flatten)]
    job: crate::graph_runtime::risk_policy::JobRiskPolicy,
}

pub(crate) fn check(body: CheckRequest) -> Value {
    let doc = match document(&body.yaml) {
        Ok(doc) => doc,
        Err(error) => return json!({"document":{"valid":false,"first_error":error_detail(&error)}}),
    };
    let mut result = json!({"document":{"valid":true}});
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
        .and_then(|ctx| crate::backtest_api::prepare_risk_strategy(&doc,&ctx.params,&ctx.interval,&ctx.job,&ctx.market).map(|_| ()));
    result["execution"] = match prepared {
        Ok(()) => json!({"target":"rust","status":"supported"}),
        Err(error) => json!({"target":"rust","status":"unsupported","first_error":error_detail(&error)}),
    };
    result
}

#[cfg(test)]
impl CheckRequest {
    pub(crate) fn for_test(yaml: &str) -> Self {
        CheckRequest { yaml: yaml.into(), validation_mode: "execution".into(), context: json!({"market":"kr","interval":"1m","symbols":["005930"],"session":"J","venue":"krx","start_date":"2026-01-01","end_date":"2026-02-01"}) }
    }
}

pub(crate) async fn handler(Json(body): Json<CheckRequest>) -> Json<Value> { Json(check(body)) }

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
}
