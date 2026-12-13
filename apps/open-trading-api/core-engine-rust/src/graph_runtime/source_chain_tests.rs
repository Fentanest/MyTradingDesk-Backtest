//! BT #77 Slice B: indicator `params` fail-closed validation and `source` chaining.
use super::*;
use crate::candle::Candle;

const BASE_DOC: &str = "version: '1.1'\nmetadata: {name: sb}\nstrategy:\n  id: sb\n  indicators:\n";
const TAIL_DOC: &str = "  entry:\n    logic: AND\n    conditions:\n      - {indicator: LAST, operator: greater_than, value: -1000000}\n  exit: {logic: OR, conditions: []}\n";

fn doc(indicators: &str, last: &str) -> String {
    format!("{BASE_DOC}{indicators}{}", TAIL_DOC.replace("LAST", last))
}

fn bars40() -> Vec<Candle> {
    (0..40usize)
        .map(|i| {
            let close = 100.0 + i as f64 * 0.5 + (i % 5) as f64 * 0.8;
            Candle::new(
                86_400 * 1000 + i as i64 * 86_400,
                close - 0.2,
                close + 1.2,
                close - 0.9,
                close,
                1000.0 + (i % 7) as f64 * 500.0,
            )
        })
        .collect()
}

fn plan_of(yaml: &str) -> Result<RuntimeGraphPlan, String> {
    let strategy = crate::parser::parse_yaml_str(yaml).map_err(|e| e.to_string())?;
    crate::graph_runtime::model::build_plan_from_strategy(&strategy, &BTreeMap::new()).map(|plan| plan.unwrap_or_else(|| panic!("no plan for {yaml}")))
}

fn series_of(yaml: &str, alias: &str) -> Vec<f64> {
    let plan = plan_of(yaml).unwrap();
    build_indicator_cache(&plan, &bars40(), None)[alias].clone()
}

// Independent reference implementations (do not reuse `indicators::*`).
fn ref_sma(v: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; v.len()];
    let start = v.iter().position(|x| x.is_finite()).unwrap();
    for i in (start + n - 1)..v.len() {
        out[i] = v[i + 1 - n..=i].iter().sum::<f64>() / n as f64;
    }
    out
}
fn ref_ema(v: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; v.len()];
    let start = v.iter().position(|x| x.is_finite()).unwrap();
    let k = 2.0 / (n as f64 + 1.0);
    let seed_at = start + n - 1;
    out[seed_at] = v[start..=seed_at].iter().sum::<f64>() / n as f64;
    for i in seed_at + 1..v.len() {
        out[i] = v[i] * k + out[i - 1] * (1.0 - k);
    }
    out
}
fn ref_rsi(c: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; c.len()];
    let d: Vec<f64> = (1..c.len()).map(|i| c[i] - c[i - 1]).collect();
    let mut g = d[..n].iter().map(|x| x.max(0.0)).sum::<f64>() / n as f64;
    let mut l = d[..n].iter().map(|x| (-x).max(0.0)).sum::<f64>() / n as f64;
    out[n] = 100.0 - 100.0 / (1.0 + g / l);
    for i in n + 1..c.len() {
        g = (g * (n as f64 - 1.0) + d[i - 1].max(0.0)) / n as f64;
        l = (l * (n as f64 - 1.0) + (-d[i - 1]).max(0.0)) / n as f64;
        out[i] = 100.0 - 100.0 / (1.0 + g / l);
    }
    out
}
fn ref_obv(c: &[f64], vol: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; c.len()];
    for i in 1..c.len() {
        out[i] = out[i - 1] + if c[i] > c[i - 1] { vol[i] } else if c[i] < c[i - 1] { -vol[i] } else { 0.0 };
    }
    out
}

fn close(candles: &[Candle]) -> Vec<f64> { candles.iter().map(|c| c.close).collect() }

fn assert_close(label: &str, got: f64, want: f64) {
    eprintln!("GOLDEN {label} = {got:.12}");
    assert!((got - want).abs() <= 1e-9, "{label}: {got} != {want}");
}

#[test]
fn sb_golden_chain_values_match_independent_reference() {
    let candles = bars40();
    let c = close(&candles);
    let rsi = ref_rsi(&c, 14);
    let rsi_ind = "    - {id: rsi, alias: rsi14, params: {period: 14}}\n";

    let sma = series_of(&doc(&format!("{rsi_ind}    - {{id: sma, alias: s, params: {{period: 9, source: rsi14}}}}\n"), "s"), "s");
    let want = ref_sma(&rsi, 9);
    assert!(sma[..22].iter().all(|v| v.is_nan()) && sma[22].is_finite());
    assert_close("SMA(RSI14,9)[22]", sma[22], want[22]);
    assert_close("SMA(RSI14,9)[39]", sma[39], want[39]);

    let ema = series_of(&doc(&format!("{rsi_ind}    - {{id: ema, alias: e, params: {{period: 9, source: rsi14}}}}\n"), "e"), "e");
    let want = ref_ema(&rsi, 9);
    assert!(ema[..22].iter().all(|v| v.is_nan()) && ema[22].is_finite());
    assert_close("EMA(RSI14,9)[22]", ema[22], want[22]);
    assert_close("EMA(RSI14,9)[39]", ema[39], want[39]);

    let vol: Vec<f64> = candles.iter().map(|k| k.volume).collect();
    let obv = ref_obv(&c, &vol);
    let e = series_of(&doc("    - {id: obv, alias: obv1}\n    - {id: ema, alias: e, params: {period: 10, source: obv1}}\n", "e"), "e");
    assert_close("EMA(OBV,10)[39]", e[39], ref_ema(&obv, 10)[39]);

    let hlc3: Vec<f64> = candles.iter().map(|k| (k.high + k.low + k.close) / 3.0).collect();
    let e = series_of(&doc("    - {id: ema, alias: e, params: {period: 10, source: hlc3}}\n", "e"), "e");
    assert_close("EMA(hlc3,10)[39]", e[39], ref_ema(&hlc3, 10)[39]);
    let s = series_of(&doc("    - {id: sma, alias: s, params: {period: 10, source: volume}}\n", "s"), "s");
    assert_close("SMA(volume,10)[39]", s[39], ref_sma(&vol, 10)[39]);

    // Bollinger on RSI (all outputs): upper and percent_b.
    let bb_doc = |out: &str| doc(&format!("{rsi_ind}    - {{id: bollinger, alias: bb, output: {out}, params: {{period: 10, std: 2.0, source: rsi14}}}}\n"), "bb");
    let mean = ref_sma(&rsi, 10);
    let sd = |i: usize| (rsi[i - 9..=i].iter().map(|x| (x - mean[i]).powi(2)).sum::<f64>() / 10.0).sqrt();
    let upper = series_of(&bb_doc("upper"), "bb");
    assert_close("BB(RSI14,10,2)upper[39]", upper[39], mean[39] + 2.0 * sd(39));
    let pb = series_of(&bb_doc("percent_b"), "bb");
    let (lo, up) = (mean[39] - 2.0 * sd(39), mean[39] + 2.0 * sd(39));
    assert_close("BB(RSI14,10,2)percent_b[39]", pb[39], (rsi[39] - lo) / (up - lo));
    assert!(upper[..23].iter().all(|v| v.is_nan()) || upper[..22].iter().all(|v| v.is_nan()));

    // Three-level chain EMA(SMA(RSI14,5),5).
    let three = series_of(&doc(&format!("{rsi_ind}    - {{id: sma, alias: s5, params: {{period: 5, source: rsi14}}}}\n    - {{id: ema, alias: e5, params: {{period: 5, source: s5}}}}\n"), "e5"), "e5");
    assert_close("EMA(SMA(RSI14,5),5)[39]", three[39], ref_ema(&ref_sma(&rsi, 5), 5)[39]);
}

#[test]
fn sb_default_and_close_source_are_identical_to_no_source() {
    let a = series_of(&doc("    - {id: ema, alias: e, params: {period: 9}}\n", "e"), "e");
    let b = series_of(&doc("    - {id: ema, alias: e, params: {period: 9, source: close}}\n", "e"), "e");
    assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
}

#[test]
fn sb_chain_replay_prefix_matches_full_series() {
    let plan = plan_of(&doc("    - {id: rsi, alias: rsi14, params: {period: 14}}\n    - {id: ema, alias: e, params: {period: 9, source: rsi14}}\n", "e")).unwrap_or_else(|e| panic!("{e}"));
    let candles = bars40();
    let full = build_indicator_cache(&plan, &candles, None)["e"].clone();
    let mut replay = build_replay_indicator_cache(&plan, &candles, None);
    for end in [23usize, 30, 40] {
        let cache = replay.for_prefix(&plan, &candles[..end], None);
        assert_eq!(cache["e"][end - 1].to_bits(), full[end - 1].to_bits(), "prefix {end}");
    }
}

fn err_of(yaml: &str) -> String {
    plan_of(yaml).err().unwrap_or_else(|| "OK".to_string())
}

#[test]
fn sb_b1_unknown_key_and_bad_types_fail_closed() {
    let one = |params: &str| err_of(&doc(&format!("    - {{id: sma, alias: s, params: {{{params}}}}}\n"), "s"));
    assert!(one("peroid: 20").starts_with("UNKNOWN_EXECUTION_KEY:"), "{}", one("peroid: 20"));
    for bad in ["period: abc", "period: true", "period: null", "period: ''", "period: [1]"] {
        let e = one(bad);
        // Parameter resolution (typed `PARAM_TYPE_MISMATCH`) may reject first; the
        // indicator-level code is asserted exactly on the shared validator below.
        assert!(e.starts_with("INDICATOR_PARAMETER_INVALID:") || e.starts_with("PARAM_TYPE_MISMATCH:"), "{bad} -> {e}");
    }
    use serde_json::json;
    for bad in [json!("abc"), json!(true), json!(null), json!(""), json!([1]), json!({"a": 1})] {
        let params = BTreeMap::from([("period".to_string(), bad.clone())]);
        let e = crate::indicator_map::validate_indicator_params("sma", "value", &params, "p", false).unwrap_err();
        assert!(e.starts_with("INDICATOR_PARAMETER_INVALID:") && e.contains("'sma'") && e.contains("'period'"), "{bad} -> {e}");
    }
    let numeric_text = BTreeMap::from([("period".to_string(), json!("20"))]);
    assert!(crate::indicator_map::validate_indicator_params("sma", "value", &numeric_text, "p", false).is_ok());
    let nan = BTreeMap::from([("period".to_string(), json!("NaN"))]);
    assert!(crate::indicator_map::validate_indicator_params("sma", "value", &nan, "p", false).is_err());
    let overnight = BTreeMap::from([("allow_overnight".to_string(), json!(true))]);
    assert!(crate::indicator_map::validate_indicator_params("time_window_guard", "value", &overnight, "p", false).is_ok());
    assert_eq!(one("period: 20"), "OK");
    // Branch-only keys stay valid for their indicator.
    let regime = |out: &str, key: &str| err_of(&doc(&format!("    - {{id: rsi_regime, alias: r, output: {out}, params: {{{key}: 55}}}}\n"), "r"));
    assert_eq!(regime("bull", "bear_ceiling"), "OK");
    assert_eq!(regime("bear", "bull_floor"), "OK");
    // `source` is rejected on unsupported indicators (atr) by the same check.
    let atr = err_of(&doc("    - {id: atr, alias: a, params: {period: 14, source: close}}\n", "a"));
    assert!(atr.starts_with("UNKNOWN_EXECUTION_KEY:"), "{atr}");
}

#[test]
fn sb_b1_parser_validate_rejects_typo_but_allows_param_refs() {
    let typo = crate::parser::parse_yaml_str(&doc("    - {id: sma, alias: s, params: {peroid: 20}}\n", "s")).unwrap();
    let report = crate::parser::validate(&typo);
    assert!(report.errors.iter().any(|e| e.starts_with("UNKNOWN_EXECUTION_KEY:")), "{:?}", report.errors);
    let refd = "version: '1.1'\nmetadata: {name: sb}\nstrategy:\n  id: sb\n  params:\n    p: {type: number, default: 10}\n  indicators:\n    - {id: sma, alias: s, params: {period: $p}}\n  entry:\n    logic: AND\n    conditions:\n      - {indicator: s, operator: greater_than, value: 0}\n  exit: {logic: OR, conditions: []}\n";
    let ok = crate::parser::parse_yaml_str(refd).unwrap();
    let errors: Vec<_> = crate::parser::validate(&ok).errors.into_iter().filter(|e| e != "exit has no conditions").collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn sb_b2_unknown_source_and_cycles_fail_closed() {
    let e = err_of(&doc("    - {id: ema, alias: e, params: {period: 9, source: nonexistent}}\n", "e"));
    assert!(e.starts_with("INDICATOR_SOURCE_INVALID:") && e.contains("nonexistent"), "{e}");
    let e = err_of(&doc("    - {id: ema, alias: a, params: {period: 9, source: a}}\n", "a"));
    assert!(e.starts_with("INDICATOR_SOURCE_CYCLE:"), "{e}");
    let e = err_of(&doc("    - {id: ema, alias: a, params: {period: 9, source: b}}\n    - {id: sma, alias: b, params: {period: 9, source: a}}\n", "a"));
    assert!(e.starts_with("INDICATOR_SOURCE_CYCLE:") && e.contains("a -> b -> a"), "{e}");
}

#[test]
fn sb_c1_cumulative_warmup_rsi14_then_sma9_is_23_bars() {
    let plan = plan_of(&doc("    - {id: rsi, alias: rsi14, params: {period: 14}}\n    - {id: sma, alias: s, params: {period: 9, source: rsi14}}\n", "s")).unwrap();
    let need = crate::c1_preparation::preparation::strategy_requirements("1d", [], Some(&plan)).unwrap();
    assert_eq!(need.series("self", "1d"), 23);
    let plain = plan_of(&doc("    - {id: sma, alias: s, params: {period: 9}}\n", "s")).unwrap();
    assert_eq!(crate::c1_preparation::preparation::strategy_requirements("1d", [], Some(&plain)).unwrap().series("self", "1d"), 9);
}

#[test]
fn sb_existing_kis_yaml_corpus_has_no_false_rejections() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.to_string_lossy().ends_with(".kis.yaml") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for rel in ["../backtester/templates", "../backtester/templates_experimental", "../backtester/kis_backtest/file/templates", "../backtester/tests/fixtures", "../../../contracts/strategy/fixtures"] {
        walk(&root.join(rel), &mut files);
    }
    assert!(files.len() >= 400, "corpus not found: {}", files.len());
    let mut parsed = 0;
    let mut offenders = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let Ok(strategy) = crate::parser::parse_yaml_str(&text) else { continue };
        parsed += 1;
        for error in crate::parser::validate(&strategy).errors {
            if ["UNKNOWN_EXECUTION_KEY", "INDICATOR_PARAMETER_INVALID", "INDICATOR_SOURCE_"].iter().any(|code| error.starts_with(code)) {
                offenders.push(format!("{}: {error}", file.display()));
            }
        }
    }
    eprintln!("CORPUS files={} parsed={parsed} offenders={}", files.len(), offenders.len());
    assert!(offenders.is_empty(), "{offenders:#?}");
}

fn scoped_doc(indicators: &str, conditions: &str) -> String {
    format!("{BASE_DOC}{indicators}  entry:\n    logic: AND\n    conditions:\n{conditions}  exit: {{logic: OR, conditions: []}}\n")
}

#[test]
fn sb_parent_without_explicit_series_inherits_child_series() {
    let ok = scoped_doc(
        "    - {id: rsi, alias: rsi14, params: {period: 14}}\n    - {id: sma, alias: rsi_ma, params: {period: 9, source: rsi14}}\n",
        "      - {indicator: rsi_ma, operator: greater_than, value: 0, series_timeframe: 15m}\n",
    );
    assert_eq!(err_of(&ok), "OK");
}

#[test]
fn sb_explicit_series_mismatch_and_benchmark_parent_are_rejected() {
    let mismatch = scoped_doc(
        "    - {id: rsi, alias: rsi14, params: {period: 14}}\n    - {id: sma, alias: rsi_ma, params: {period: 9, source: rsi14}}\n",
        "      - {indicator: rsi_ma, operator: greater_than, value: 0, series_timeframe: 15m}\n      - {indicator: rsi14, operator: greater_than, value: 0, series_timeframe: 1d}\n",
    );
    let e = err_of(&mismatch);
    assert!(e.starts_with("INDICATOR_SOURCE_INVALID:") && e.contains("rsi14"), "{e}");
    let beta = scoped_doc(
        "    - {id: beta, alias: b, params: {period: 20}}\n    - {id: sma, alias: bma, params: {period: 9, source: b}}\n",
        "      - {indicator: bma, operator: greater_than, value: 0}\n",
    );
    let e = err_of(&beta);
    assert!(e.starts_with("INDICATOR_SOURCE_INVALID:") && e.contains("beta"), "{e}");
}
