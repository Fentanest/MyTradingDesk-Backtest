//! U36 invalid inputs: HMA(1), MassIndex sumPeriod=0, and Sol's CHOP(1).
use std::collections::BTreeMap;
use serde_json::{json, Value};
use crate::parser;

fn assert_preflight_rejected(yaml: &str, overrides: BTreeMap<String, Value>, native: &str) {
    let doc = parser::parse_yaml_str(yaml).unwrap();
    let error = crate::backtest_api::prepare_strategy(&doc, &overrides, "1d", "kr").unwrap_err();
    assert!(error.starts_with("INDICATOR_PARAMETER_INVALID: strategy.indicators[0].params"), "{error}");
    assert!(error.contains("Parameter"), "{error}");
    assert_eq!(crate::strategy::conditions_from_strategy_staged_with_params(&doc, &overrides).unwrap_err(), error);
    assert!(crate::strategy_build::build_custom_strategy_artifact("invalid", native, None)
        .unwrap_err().starts_with("INDICATOR_PARAMETER_INVALID: entry.conditions[0].left"));

    // Use the original unresolved params in the builder graph, including the override.
    let indicator = &doc.strategy.indicators.as_ref().unwrap()[0];
    let graph = json!({"entry_trigger":"bar_close", "nodes":[
        {"id":"trigger_bar_close", "kind":"trigger", "data":{"trigger":"bar_close"}},
        {"id":"i", "kind":"indicator", "data":{"indicator_id":indicator.id, "params":indicator.params}}
    ], "edges":[]});
    let builder = json!({"algorithm":{"runtimeParams":[{"name":"p","defaultValue":25}], "graph":graph}});
    let graph_error = crate::graph_runtime::model::build_plan_from_builder_state(&builder, &overrides).unwrap_err();
    assert!(graph_error.starts_with("INDICATOR_PARAMETER_INVALID: graph.nodes.i.data.params"), "{graph_error}");
    let mut graph_doc = doc.clone();
    graph_doc.strategy.indicators = None;
    graph_doc.strategy.entry = None;
    graph_doc.strategy.graph = Some(serde_json::from_value(graph).unwrap());
    assert_eq!(crate::backtest_api::prepare_strategy(&graph_doc, &overrides, "1d", "kr").unwrap_err(), graph_error);

}

#[test]
fn u36_preflight_hma_sol_counterexample() {
    // The exact strategy text from Sol's preflight-probe.rs.
    assert_preflight_rejected(r#"
version: '1.1'
metadata:
  name: Reviewer HMA invalid
strategy:
  id: reviewer_hma_invalid
  indicators:
    - id: hma
      alias: h
      params: {period: 1}
  entry:
    logic: AND
    conditions:
      - indicator: h
        operator: greater_than
        value: 0
"#, BTreeMap::new(), "hma(1) > 0");
}

#[test]
fn u36_preflight_mass_index_final_parameter() {
    assert_preflight_rejected(r#"
version: '1.1'
metadata: {name: MassIndex invalid}
strategy:
  id: mass_index_invalid
  params:
    p: {type: int, default: 25}
  indicators:
    - id: mass_index
      alias: m
      params: {ema_period: 9, sum_period: $p}
  entry:
    logic: AND
    conditions:
      - {indicator: m, operator: greater_than, value: 0}
"#, BTreeMap::from([("p".into(), json!(0))]), "mass_index(9,0) > 0");
}

#[test]
fn u36_preflight_chop_sol_counterexample() {
    // The exact strategy text from Sol's chop-one-probe.rs; no parameter variants.
    assert_preflight_rejected(r#"
version: '1.1'
metadata:
  name: Reviewer CHOP invalid
strategy:
  id: reviewer_chop_invalid
  indicators:
    - id: chop
      alias: h
      params: {period: 1}
  entry:
    logic: AND
    conditions:
      - indicator: h
        operator: greater_than
        value: 0
"#, BTreeMap::new(), "chop(1) > 0");
}

#[test]
fn u36c_indicator_regression_undefined_parameter_preflight() {
    // One counterexample: Fit.Line with x=[1] has zero slope denominator.
    assert_preflight_rejected(r#"
version: '1.1'
metadata: {name: Regression undefined}
strategy:
  id: regression_invalid
  indicators:
    - id: regression
      alias: r
      params: {period: 1}
  entry:
    logic: AND
    conditions:
      - {indicator: r, operator: greater_than, value: 0}
"#, BTreeMap::new(), "regression(1) > 0");
}

#[test]
fn u36d_indicator_kvo_signal_parameter_preflight() {
    // One constructor-invalid parameter, through API/graph/legacy/watch-bot activation.
    assert_preflight_rejected(r#"
version: '1.1'
metadata: {name: KVO invalid signal}
strategy:
  id: kvo_invalid
  indicators:
    - id: kvo
      alias: k
      params: {fast: 34, slow: 55, signal: 0}
  entry:
    logic: AND
    conditions:
      - {indicator: k, operator: greater_than, value: 0}
"#, BTreeMap::new(), "kvo(34,55,0) > 0");
}
