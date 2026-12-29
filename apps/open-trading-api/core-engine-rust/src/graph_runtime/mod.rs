use serde_json::Value;
use serde_yaml::Value as YamlValue;

/// Price/series fields shared by expression evaluation and graph validation.
pub(crate) fn is_price_field(name: &str) -> bool {
    matches!(
        name.trim(),
        "close" | "open" | "high" | "low" | "volume" | "change" | "price"
    )
}

/// Trimmed, non-empty JSON string.
pub(crate) fn json_string(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Trimmed, non-empty YAML string value.
pub(crate) fn yaml_string_value(value: &YamlValue) -> Option<String> {
    match value {
        YamlValue::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        _ => None,
    }
}

/// Trimmed, non-empty YAML string.
pub(crate) fn yaml_string(value: Option<&YamlValue>) -> Option<String> {
    value.and_then(yaml_string_value)
}

pub mod expression;
pub mod interpreter;
pub mod model;
pub mod replay;
pub mod state;
pub mod risk_policy;

#[cfg(test)]
mod default_template_signal_tests;

#[cfg(test)]
mod u7_tests;

#[cfg(test)]
mod u7_legacy_builder_tests;

#[cfg(test)]
mod flow_editor_audit_tests;

pub mod protection;
