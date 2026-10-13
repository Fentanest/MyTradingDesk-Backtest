use super::*;
use crate::{dsl, parser, strategy};
use crate::graph_runtime::model::build_plan_from_strategy;

#[test]
fn condition_f02_f05_graph_legacy_signals() {
    for name in ["F02-rhs-operator", "F05-first-cross"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../../contracts/strategy/fixtures/{name}.kis.yaml"));
        let source = std::fs::read_to_string(path).unwrap();
        let raw: serde_yaml::Value = serde_yaml::from_str(&source).unwrap();
        let spec = &raw["metadata"]["u2"];
        let document = parser::parse_yaml_str(&source).unwrap();
        let plan = build_plan_from_strategy(&document, &BTreeMap::new()).unwrap().unwrap();
        let legacy = strategy::conditions_from_strategy(&document).unwrap().0.unwrap();
        let mut candles = Vec::new();
        for (bar, close) in spec["close"].as_sequence().unwrap().iter().enumerate() {
            candles.push(Candle::new(bar as i64, 100.0, 101.0, 80.0,
                close.as_f64().unwrap_or(f64::NAN), spec["volume"][bar].as_f64().unwrap()));
            let cache = build_indicator_cache(&plan, &candles, None);
            for (index, expected) in spec["expected"][bar].as_sequence().unwrap().iter().enumerate() {
                let node = plan.nodes.values().find(|node|
                    node.id.ends_with(&format!("entry_condition_{}", index + 1))).unwrap();
                let graph = evaluate_condition_node(node, &candles, &cache, &BTreeMap::new(),
                    &plan.params, None, &BTreeMap::new()).unwrap();
                let legacy = dsl::eval_expr(&legacy.exprs[index], &candles).unwrap_or(false);
                assert_eq!(graph, expected.as_bool().unwrap(), "{name} bar={bar} condition={index}");
                assert_eq!(legacy, graph, "{name} legacy bar={bar} condition={index}");
            }
        }
    }
}

#[test]
fn condition_startup_errors() {
    let source = include_str!("../../../../../contracts/strategy/fixtures/F02-rhs-operator.kis.yaml");
    for (key, value, code) in [
        ("operator", serde_yaml::Value::from("mystery"), "OPERATOR_UNSUPPORTED"),
        ("operator", serde_yaml::Value::from("between"), "OPERATOR_BETWEEN_UNRESOLVED"),
        ("compare_scalar", serde_yaml::Value::from(0), "COMPARE_DIV_ZERO"),
        ("compare_operation", serde_yaml::Value::from("pow"), "COMPARE_OPERATION_INVALID"),
        ("value", serde_yaml::Value::from(100), "RHS_AMBIGUOUS"),
    ] {
        let mut raw: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
        let cond = &mut raw["strategy"]["entry"]["conditions"][0];
        if code == "COMPARE_DIV_ZERO" { cond["compare_operation"] = "div".into(); }
        cond[key] = value;
        let yaml = serde_yaml::to_string(&raw).unwrap();
        assert!(parser::parse_yaml_str(&yaml).unwrap_err().to_string().contains(code));
        // Typed callers bypassing the parser must still fail before graph or legacy execution.
        let document: parser::KisStrategy = serde_yaml::from_str(&yaml).unwrap();
        assert!(build_plan_from_strategy(&document, &BTreeMap::new()).unwrap_err().contains(code));
        assert!(strategy::conditions_from_strategy(&document).unwrap_err().contains(code));
    }
}

/// SPL-S7b U11 F04: the indicator-reference part of F04 (indicators + entry) executes.
/// The F04 document itself is a round-trip fixture (graph section only runs start/compare),
/// so this executes its declarations: missing alias -> sma_1, two MACD aliases with
/// signal/histogram outputs, compare_output + scalar. Graph (WTS evaluation) == legacy DSL.
fn f04_reference_document() -> parser::KisStrategy {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures/F04-indicator-references.kis.yaml");
    let mut raw: serde_yaml::Value = serde_yaml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for key in ["builder_mode", "graph", "state", "trading", "exit"] {
        raw["strategy"].as_mapping_mut().unwrap().remove(key);
    }
    for key in ["risk", "watch_bot", "ui"] {
        raw.as_mapping_mut().unwrap().remove(key);
    }
    parser::parse_yaml_str(&serde_yaml::to_string(&raw).unwrap()).unwrap()
}

fn f04_closes() -> Vec<f64> {
    // Flat 50, fall 30, rise 40: MACD signal crosses above 0.9 x histogram as the fall starts.
    (0..120).map(|i| match i { 0..50 => 100.0, 50..80 => 149.0 - i as f64, _ => i as f64 - 10.0 }).collect()
}

#[test]
fn condition_f04_indicator_references_execute() {
    let document = f04_reference_document();
    let conditions = &document.strategy.entry.as_ref().unwrap().conditions;
    assert_eq!(conditions[0].indicator, "sma_1");
    let plan = build_plan_from_strategy(&document, &BTreeMap::new()).unwrap().unwrap();
    let legacy = strategy::conditions_from_strategy(&document).unwrap().0.unwrap();
    let (mut candles, mut counts) = (Vec::new(), [[0; 2]; 2]);
    for (bar, close) in f04_closes().into_iter().enumerate() {
        candles.push(Candle::new(bar as i64 * 60, close, close + 1.0, close - 1.0, close, 1000.0));
        let cache = build_indicator_cache(&plan, &candles, None);
        for alias in ["sma_1", "macd_signal", "macd_histogram"] {
            assert_eq!(cache[alias].len(), candles.len(), "{alias}");
        }
        for index in 0..2 {
            let node = plan.nodes.values().find(|node|
                node.id.ends_with(&format!("entry_condition_{}", index + 1))).unwrap();
            let graph = evaluate_condition_node(node, &candles, &cache, &BTreeMap::new(),
                &plan.params, None, &BTreeMap::new()).unwrap();
            assert_eq!(dsl::eval_expr(&legacy.exprs[index], &candles).unwrap_or(false), graph,
                "F04 bar={bar} condition={index}");
            counts[index][graph as usize] += 1;
        }
    }
    // Non-vacuous: each reference condition is both false and true somewhere.
    assert!(counts.iter().all(|c| c[0] > 0 && c[1] > 0), "{counts:?}");
    println!("F04_EXEC conditions(false,true)={counts:?}");
}
