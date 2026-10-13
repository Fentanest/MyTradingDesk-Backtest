use super::*;
use serde_json::json;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../../contracts/strategy/fixtures/{name}.kis.yaml"))).unwrap()
}

#[test]
fn param_nested_state_and_location_contract() {
    let mut doc: Value = serde_yaml::from_str(&fixture("F03-param-resolution")).unwrap();
    doc["strategy"]["state"] = serde_yaml::from_str("variables: [{name: memo, initial_value: {values: ['$p', '$enabled']}}]").unwrap();
    doc["strategy"]["graph"] = serde_yaml::from_str("nodes: [{id: write, kind: state, data: {state_action: write, variable: memo, write_expression: '$p'}}]").unwrap();
    let strategy = crate::parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap()).unwrap();
    let (resolved, params) = resolve(&strategy, &BTreeMap::new()).unwrap();
    assert_eq!(params["enabled"], json!(true));
    assert_eq!(resolved.strategy.graph.as_ref().unwrap().nodes[0].data["write_expression"].as_str(), Some("10"));
    let initial = resolved.strategy.state.unwrap().variables[0].initial_value.clone().unwrap();
    assert_eq!(initial["values"][0].as_i64(), Some(10));
    assert_eq!(initial["values"][1].as_bool(), Some(true));
    assert_eq!(resolved.metadata.description.as_deref(), Some("$p is display text, not interpolation"));
    doc["strategy"]["entry"]["conditions"][0]["output"] = Value::String("$p".into());
    assert!(crate::parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap()).unwrap_err().to_string().contains("PARAM_REFERENCE_INVALID"));
}
