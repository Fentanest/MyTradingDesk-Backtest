//! Harness A uses the real parser, preflight, graph evaluator and portfolio loop.
use super::*;
use crate::{backtest_api::prepare_risk_strategy, candle::Candle, parser};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

fn compare(expected: &Value, actual: &Value, path: &str) {
    match expected {
        Value::Object(object) => {
            assert_eq!(
                object.len(),
                actual.as_object().expect(path).len(),
                "{path}: fields"
            );
            for (key, value) in object {
                compare(value, &actual[key], &format!("{path}.{key}"));
            }
        }
        Value::Array(array) => {
            let got = actual.as_array().expect(path);
            assert_eq!(array.len(), got.len(), "{path}: length");
            for (i, (a, b)) in array.iter().zip(got).enumerate() {
                compare(a, b, &format!("{path}[{i}]"));
            }
        }
        Value::Number(number) => {
            let a = number.as_f64().unwrap();
            let b = actual
                .as_f64()
                .unwrap_or_else(|| panic!("{path}: expected {expected}, got {actual}"));
            if [".bar", ".ts", ".qty", ".cost", ".daily_buys"]
                .iter()
                .any(|suffix| path.ends_with(suffix))
            {
                assert_eq!(
                    expected.as_i64(),
                    actual.as_i64(),
                    "{path}: integer mismatch"
                );
            } else {
                assert!(
                    (a - b).abs() <= 1e-9 + 1e-9 * a.abs().max(b.abs()),
                    "{path}: expected {a}, got {b}"
                );
            }
        }
        _ => assert_eq!(expected, actual, "{path}"),
    }
}

#[test]
fn spl_harness_a_f15_f18() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures");
    let mut selected = 0;
    let mut bars = 0;
    let mut traces = Vec::new();
    for name in [
        "F15-protect-exit",
        "F16-daily-buys",
        "F17-bull-partial-sell",
        "F18-scope-write-reject",
    ] {
        let input: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join(format!("{name}.json"))).unwrap(),
        )
        .unwrap();
        let expected: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join(format!("{name}.expected.json"))).unwrap(),
        )
        .unwrap();
        for case in input["cases"].as_array().unwrap() {
            selected += 1;
            let id = case["id"].as_str().unwrap();
            let wanted = expected["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == id)
                .unwrap();
            let parsed = parser::parse_yaml_str(&serde_yaml::to_string(&case["document"]).unwrap());
            if name.starts_with("F18") {
                let wanted = &wanted["expected"]["rust_replay"];
                let got = parsed.map_err(|e| e.to_string()).and_then(|doc| {
                    prepare_risk_strategy(&doc, &BTreeMap::new(), "5m", &Default::default(), "kr")
                        .map(|_| ())
                });
                if wanted["result"] == "accepted" {
                    got.unwrap();
                } else {
                    // F18 comparison: 「코드: 경로」, optionally followed by 「: 상세」.
                    let error = got.unwrap_err();
                    let first = format!(
                        "{}: {}",
                        wanted["code"].as_str().unwrap(),
                        wanted["path"].as_str().unwrap()
                    );
                    assert!(
                        error == first || error.starts_with(&format!("{first}: ")),
                        "{id}: {error}"
                    );
                }
                println!("{id}: matched; first divergent bar=none");
                traces.push(json!({"id":id,"result":"matched","first_divergent_bar":null}));
                continue;
            }
            let doc = parsed.unwrap();
            let exec = &case["execution"];
            let interval = exec["timeframe"].as_str().unwrap();
            let (_, _, plan) =
                prepare_risk_strategy(&doc, &BTreeMap::new(), interval, &Default::default(), "kr")
                    .unwrap();
            let plan = plan.expect(id);
            let mut req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
                strategy_id: id.into(),
                interval: interval.into(),
                market: "kr".into(),
                session: Some("J".into()),
                venue: Some("krx".into()),
                initial_capital: exec["initial_cash"].as_f64().unwrap(),
                commission_rate: exec["commission_rate_pct"].as_f64().unwrap() / 100.0,
                tax_rate: exec["tax_rate_pct"].as_f64().unwrap() / 100.0,
                slippage: 0.0,
                ..Default::default()
            };
            let mut actual = serde_json::Map::new();
            let mut candles_by_symbol = HashMap::new();
            for (symbol, rows) in case["symbols"].as_object().unwrap() {
                let candles = rows
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|bar| {
                        let ts = bar["ts"].as_i64().unwrap();
                        let settled = bar["settled_at"].as_i64().unwrap();
                        req.bar_settlements.insert(ts, settled);
                        let date = chrono::DateTime::from_timestamp(settled, 0)
                            .unwrap()
                            .with_timezone(&chrono_tz::Asia::Seoul)
                            .format("%Y-%m-%d")
                            .to_string();
                        assert_eq!(date, bar["trading_date"].as_str().unwrap());
                        Candle::new(
                            ts,
                            bar["open"].as_f64().unwrap(),
                            bar["high"].as_f64().unwrap(),
                            bar["low"].as_f64().unwrap(),
                            bar["close"].as_f64().unwrap(),
                            bar["volume"].as_f64().unwrap(),
                        )
                    })
                    .collect::<Vec<_>>();
                bars += candles.len();
                req.symbols.push(symbol.clone());
                candles_by_symbol.insert(symbol.clone(), candles);
            }

            for (symbol, candles) in &candles_by_symbol {
                let session_definition = crate::session_evaluation::SessionContracts::load().unwrap()
                    .session("J").unwrap().clone();
                let (_, stats) = super::portfolio::run_single_symbol(
                    symbol,
                    req.initial_capital / req.symbols.len() as f64,
                    candles,
                    None,
                    None,
                    Some(&plan),
                    None,
                    Some(&session_definition),
                    &req,
                    req.candle_interval().unwrap(),
                ).unwrap();
                actual.insert(symbol.clone(), json!(stats.trace));
            }
            compare(&wanted["trace"], &Value::Object(actual.clone()), id);
            println!("{id}: matched; first divergent bar=none");
            traces.push(
                json!({"id":id,"result":"matched","first_divergent_bar":null,"trace":actual}),
            );
        }
    }
    assert_eq!(selected, 50); // F15~F17 19 + F18 31(SPL-S7b 첫 오류 23 추가)
    println!("SPL_HARNESS_A selected={selected} bars={bars} first_divergent_bar=none");
    if let Ok(path) = std::env::var("SPL_TRACE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec_pretty(&traces).unwrap()).unwrap();
    }
}

#[test]
fn spl_us_ledger_and_latch_settlement() {
    use crate::graph_runtime::protection::*;
    // USD example from S0-F1 plus zero-quantity unresolved-intent latch invariant.
    let mut state = ProtectState::default();
    let config = ProtectConfig {
        protect: Some(ProfitConfig {
            activation_profit_pct: 10.0,
            protect_profit_pct: 3.0,
        }),
        ..Default::default()
    };
    on_fill(&mut state, FillSide::Buy, 10, 100.0, true);
    let ledger = LedgerView {
        qty: 10,
        cost: 10_000_000,
        scale: 10_000,
    };
    let result = on_bar(
        &config,
        &mut state,
        ledger,
        BarInput {
            ts: 1,
            settled_at: 2,
            high: 111.0,
            close: 111.0,
            bull: None,
            atr: None,
        },
    );
    assert_eq!(result.protect_line, Some(103.0));
    on_bar(
        &config,
        &mut state,
        ledger,
        BarInput {
            ts: 2,
            settled_at: 3,
            high: 102.0,
            close: 102.0,
            bull: None,
            atr: None,
        },
    );
    on_fill(&mut state, FillSide::Sell, 0, 102.0, false);
    assert!(state.latched);
    assert!(!settle_latch(&mut state, 0, 1));
    assert_eq!(state.peak, None);
    assert_eq!(state.cursor_ts, Some(2));
    assert!(settle_latch(&mut state, 0, 0));
    assert!(!state.latched);
}

#[test]
fn s2_peak_advances_from_confirmed_bar_high_and_atr_trail_is_fail_safe() {
    use crate::graph_runtime::protection::{on_bar, on_fill, BarInput, FillSide, LedgerView, ProtectConfig, ProtectState, TrailConfig};
    let config = ProtectConfig {
        trail: Some(TrailConfig {
            percent: 0.0,
            bull_percent: None,
            activation_profit_pct: None,
            atr_period: Some(14),
            atr_multiplier: Some(2.0),
        }),
        ..Default::default()
    };
    let ledger = LedgerView { qty: 10, cost: 10_000_000, scale: 10_000 };
    let bar = |ts: i64, high: f64, close: f64, atr: Option<f64>| BarInput {
        ts, settled_at: ts + 1, high, close, bull: None, atr,
    };
    // Warm-up / NaN / non-positive ATR: no line, no latch, even far below the peak.
    for atr in [None, Some(f64::NAN), Some(0.0), Some(-1.0)] {
        let mut state = ProtectState::default();
        on_fill(&mut state, FillSide::Buy, 10, 100.0, true);
        let out = on_bar(&config, &mut state, ledger, bar(1, 120.0, 90.0, atr));
        assert_eq!(out.trail_line, None, "{atr:?}");
        assert!(!state.latched, "{atr:?}");
        assert_eq!(state.peak, Some(120.0), "peak follows bar high, not close");
    }
    // Valid ATR: line = peak(high) - ATR*mult; a close at/below it latches PROTECT_TRAIL.
    let mut state = ProtectState::default();
    on_fill(&mut state, FillSide::Buy, 10, 100.0, true);
    let out = on_bar(&config, &mut state, ledger, bar(1, 120.0, 118.0, Some(3.0)));
    assert_eq!(out.trail_line, Some(114.0));
    assert!(!state.latched);
    on_bar(&config, &mut state, ledger, bar(2, 119.0, 113.0, Some(3.0)));
    assert!(state.latched);
    assert_eq!(state.latch_reason.map(|r| r.as_str()), Some("PROTECT_TRAIL"));
}

#[test]
fn spl_calendar_completion_and_us_integer_cost() {
    let ts = chrono::DateTime::parse_from_rfc3339("2026-09-04T15:20:00+09:00")
        .unwrap()
        .timestamp();
    let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        interval: "3m".into(),
        market: "kr".into(),
        session: Some("J".into()),
        venue: Some("krx".into()),
        ..Default::default()
    };
    let bars = crate::candle_store::aggregate_stored_minutes(&[
        Candle::new(ts - 60, 100., 100., 100., 100., 7.),
        Candle::new(ts, 100., 100., 100., 100., 7.),
    ], 3);
    let stored_label = bars[0].ts;
    assert_eq!(stored_label, ts + 60); // 15:21 grid-end, actual session end 15:20.
    let candles = HashMap::from([("S".into(), bars)]);
    let clock =
        super::data_loader::bar_settlements(&req, &candles).unwrap();
    // The existing right-closed stored grid owns the absolute end label.
    assert_eq!(clock[&stored_label], ts + 60);
    let doc=parser::parse_yaml_str(r#"
version: '1.2'
metadata: {name: USD ledger}
strategy:
  id: usd-ledger
  position_sizing: {basis: fixed_qty, value: 3}
  entry: {conditions: [{indicator: volume, operator: equal, value: 7}]}
  trading: {conditions: [{indicator: volume, operator: equal, value: 6, action: scale_out, sizing_basis: fixed_quantity, sizing_value: 1}]}
risk:
  trailing_stop: {enabled: true, percent: 90}
"#).unwrap();
    let (_, _, plan) =
        prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
    let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        market: "us".into(),
        interval: "1m".into(),
        commission_rate: 0.00025,
        ..Default::default()
    };
    let candles = [
        Candle::new(ts, 100.1234, 100.1234, 100.1234, 100.1234, 7.0),
        Candle::new(ts + 60, 101.0, 101.0, 101.0, 101.0, 6.0),
    ];
    let (_, stats) = super::portfolio::run_single_symbol(
        "USD",
        10000.0,
        &candles,
        None,
        None,
        plan.as_ref(),
        None,
        None,
        &req,
        CandleInterval::Minute(1),
    ).unwrap();
    assert_eq!(stats.trace[0]["after"]["cost"], 3_004_452); // gross 3,003,702 + floor(750.9255)
    assert_eq!(stats.trace[1]["after"]["cost"], 2_002_968);
    assert_eq!(stats.realized_profits[0], 0.8264); // (1,010,000 - 252 - 1,001,484) / 10,000
    assert_eq!(stats.trace[0]["after"]["protect_peak"], 100.1234);
}

#[test]
fn spl_f1_b1_check_order_null_integer() {
    // The five review discriminators, plus U1/version precedence.
    let cases = [
        ("trailing_stop: {enabled: true, percent: 5, bull_percent: 3}\n  profit_protect: {enabled: true}", Some("risk.trailing_stop.bull_percent")),
        ("profit_protect: {enabled: true, activation_profit_pct: 5, protect_profit_pct: 10}\n  regime_guard: {enabled: true}", Some("risk.profit_protect.protect_profit_pct")),
        ("trailing_stop: {enabled: true, percent: 5, activation_profit_pct: null}", None),
        ("max_daily_buys_per_symbol: 5.0", None),
        ("regime_guard: {enabled: true, bull_floor: 40, regime_lookback: 2.0, rsi_period: 2, trend_period: 3}", None),
    ];
    for (i, (risk, expected)) in cases.iter().enumerate() {
        let yaml = format!(
            "version: '1.2'\nmetadata: {{name: probe}}\nstrategy: {{id: probe}}\nrisk:\n  {risk}\n"
        );
        let result = parser::parse_yaml_str(&yaml);
        if let Some(path) = expected {
            assert_eq!(
                result.unwrap_err().to_string(),
                format!("RISK_FIELD_INVALID: {path}")
            );
        } else {
            let parsed = result.unwrap();
            if i == 3 {
                assert_eq!(
                    parsed.risk.as_ref().unwrap().max_daily_buys_per_symbol,
                    Some(5)
                );
            }
            if i == 4 {
                assert_eq!(
                    parsed
                        .risk
                        .as_ref()
                        .unwrap()
                        .regime_guard
                        .as_ref()
                        .unwrap()
                        .regime_lookback,
                    Some(2)
                );
            }
        }
        println!("B1 review discriminator {}: matched", i + 1);
    }
    let invalid = "metadata: {name: probe}\nstrategy: {id: probe}\nrisk: {profit_protect: {enabled: true}}\nwatch_bot: {unknown: true}";
    assert_eq!(
        parser::parse_yaml_str(invalid).unwrap_err().to_string(),
        "UNKNOWN_EXECUTION_KEY: watch_bot.unknown"
    );
    let removed = "metadata: {name: probe}\nstrategy: {id: probe}\nrisk: {adaptive_exit: {}, trailing_stop: {percent: '$bad'}}";
    assert_eq!(
        parser::parse_yaml_str(removed).unwrap_err().to_string(),
        "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit"
    );
    assert!(parser::parse_yaml_str(&format!("version: '99'\n{removed}"))
        .unwrap_err()
        .to_string()
        .starts_with("SCHEMA_VERSION_UNSUPPORTED:"));
}

#[test]
fn spl_f1_b2_graph_without_risk_node() {
    let doc = parser::parse_yaml_str(
        r#"
version: '1.2'
metadata: {name: graph probe}
strategy:
  id: graph-probe
  graph:
    nodes:
      - {id: trigger, kind: trigger, data: {trigger: bar_close}}
      - {id: buy, kind: action, title: Buy, data: {action: buy}}
    edges: [{source: trigger, target: buy}]
risk: {stop_loss: {enabled: true, percent: 5}}
"#,
    )
    .unwrap();
    let (_, _, plan) =
        prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
    let plan = plan.unwrap();
    assert!(!plan.nodes.values().any(|node| node.kind == "risk"));
    let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        initial_capital: 1000.0,
        interval: "1m".into(),
        ..Default::default()
    };
    let candles = [
        Candle::new(1551661200, 100.0, 100.0, 100.0, 100.0, 1000.0),
        Candle::new(1551661260, 90.0, 90.0, 90.0, 90.0, 1000.0),
    ];
    let (_, stats) = super::portfolio::run_single_symbol(
        "S",
        1000.0,
        &candles,
        None,
        None,
        Some(&plan),
        None,
        None,
        &req,
        CandleInterval::Minute(1),
    ).unwrap();
    assert_eq!(stats.trades.len(), 1);
    assert_eq!(stats.trades[0].direction, "Buy");
    assert_eq!(stats.trades[0].quantity, 10);
    println!("B2 graph risk nodes=0, prices=100→90: Buy 10, no Sell");
    // The same stop-loss predicate retains the user-selected anchor.
    let row = crate::strategy_runtime_stock::WatchBotStockRuntime {
        graph_state: BTreeMap::from([
            ("position_state".into(), json!("in_position")),
            ("entry_price".into(), json!(100)),
            ("highest_since_entry".into(), json!(120)),
        ]),
        ..Default::default()
    };
    for (anchor, want_sell) in [("avg_entry", false), ("episode_peak", true)] {
        let yaml = format!(
            r#"
metadata: {{name: anchor probe}}
strategy:
  id: anchor-probe
  graph:
    nodes:
      - {{id: trigger, kind: trigger, data: {{trigger: bar_close}}}}
      - {{id: risk, kind: risk, data: {{rule: stop_loss, anchor: {anchor}}}}}
      - {{id: sell, kind: action, data: {{action: sell}}}}
    edges:
      - {{source: trigger, target: risk}}
      - {{source: risk, target: sell, branch: 'true'}}
risk: {{stop_loss: {{enabled: true, percent: 5}}}}
"#
        );
        let doc = parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) =
            prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
        let bar = Candle::new(1551661260, 110.0, 110.0, 110.0, 110.0, 1000.0);
        let signal =
            crate::graph_runtime::interpreter::evaluate_graph_plan(&plan.unwrap(), &row, &[bar])
                .unwrap();
        assert_eq!(
            matches!(signal.action, crate::strategy::Action::Sell),
            want_sell,
            "{anchor}"
        );
    }
}

#[test]
fn spl_f1_b3_unverified_calendar_settlements() {
    let ts = 1551661200; // Review input: 2019-03-04, 1m, empty calendar.
    let req = RunRequest {
        start_date: "2019-03-04".into(), end_date: "2019-03-04".into(),
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        symbols: vec!["S".into()],
        interval: "1m".into(),
        market: "kr".into(),
        session: Some("J".into()),
        venue: Some("krx".into()),
        initial_capital: 1000.0,
        ..Default::default()
    };
    let candles = HashMap::from([(
        "S".into(),
        vec![
            Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 7.0),
            Candle::new(ts + 60, 90.0, 90.0, 90.0, 90.0, 0.0),
        ],
    )]);
    let clock = super::data_loader::bar_settlements(&req, &candles).unwrap();
    assert_eq!(clock[&ts], ts);
    let doc = parser::parse_yaml_str("metadata: {name: calendar probe}\nstrategy: {id: calendar-probe, entry: {conditions: [{indicator: volume, operator: equal, value: 7}]}}\nrisk: {trailing_stop: {enabled: true, percent: 5}}").unwrap();
    let (_, _, plan) =
        prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
    // This directory is synthetic and empty; no operational data is read.
    let empty_dir = crate::test_temp::TestTempDir::new("spl-f1-calendar");
    let empty = empty_dir.to_path_buf();
    std::fs::create_dir_all(&empty).unwrap();
    let execution =
        super::prepare_bar_settlements(empty.to_str().unwrap(), &req, &candles, plan.as_ref())
            .unwrap();
    assert_eq!(execution.bar_settlements[&ts], ts);
    let result = super::run(&execution, &candles, None, None, plan.as_ref(), None).unwrap();
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[1].reason, "PROTECT_TRAIL");
    let mut daily_plan = plan.unwrap();
    daily_plan.risk.max_daily_buys_per_symbol = Some(1);
    let execution = super::prepare_bar_settlements(empty.to_str().unwrap(), &req, &candles, Some(&daily_plan)).unwrap();
    let limited = super::run(&execution, &candles, None, None, Some(&daily_plan), None).unwrap();
    assert_eq!(limited.trades.len(), 2);
    assert_eq!(limited.trades[1].reason, "PROTECT_TRAIL");
    assert_eq!(super::run(&req, &candles, None, None, Some(&daily_plan), None).unwrap().trades.len(), 2);
    std::fs::remove_dir(&empty).unwrap();
    println!(
        "B3 no calendar: trailing protection and daily limit replay succeeded"
    );
}

#[test]
fn spl_f1_s0_f4_full_exit_priority() {
    let start = chrono::DateTime::parse_from_rfc3339("2019-03-04T09:00:00+09:00")
        .unwrap()
        .timestamp();
    let candles = [80.0, 90.0, 100.0, 110.0, 100.0]
        .into_iter()
        .enumerate()
        .map(|(i, price)| {
            Candle::new(
                start + i as i64 * 60,
                price,
                price,
                price,
                price,
                if i == 2 { 7.0 } else { 0.0 },
            )
        })
        .collect::<Vec<_>>();
    let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        interval: "1m".into(),
        market: "kr".into(),
        session: Some("J".into()),
        venue: Some("krx".into()),
        initial_capital: 1000.0,
        ..Default::default()
    };
    let session_definition = crate::session_evaluation::SessionContracts::load().unwrap()
        .session("J").unwrap().clone();
    for (extra_risk, reason) in [
        ("", "BREAK_EVEN"),
        ("  trailing_stop: {enabled: true, percent: 5}\n", "PROTECT_TRAIL"),
        ("  trailing_stop: {enabled: true, percent: 5}\n  time_stop: {enabled: true, force_exit_at_hhmm: '09:04'}\n  entry_window: {enabled: true, allow_overnight: false}\n", "FORCE_SELL"),
    ] {
        let yaml = format!("metadata: {{name: priority}}\nstrategy: {{id: priority, position_sizing: {{basis: fixed_qty, value: 10}}, entry: {{conditions: [{{indicator: volume, operator: equal, value: 7}}]}}}}\nrisk:\n  break_even: {{enabled: true, percent: 5}}\n  regime_guard: {{enabled: true, bull_floor: 0, regime_lookback: 1, rsi_period: 1, trend_period: 1, bull_sell_fraction: 0.2}}\n{extra_risk}");
        let doc = parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
        let (_, stats) = super::portfolio::run_single_symbol("S", 1000.0, &candles, None, None, plan.as_ref(), None, Some(&session_definition), &req, CandleInterval::Minute(1)).unwrap();
        assert_eq!(stats.trades.len(), 2, "{reason}");
        assert_eq!(stats.trades[1].reason, reason);
        assert_eq!(stats.trades[1].quantity, 10);
        assert_eq!(stats.trace[4]["bull"], true);
        assert_eq!(stats.trace[4]["order"]["reason"], reason);
        println!("S0-F4 bull=true, fraction=0.2: {reason} sold all 10");
    }
}

/// #129 N1 B2: graph risk exits `trailing_stop` and `time_window_guard` are full risk exits (③),
/// exempt from the bull-market sell fraction; `take_profit` stays an ordinary sell (④) and is cut.
#[test]
fn spl_n1_b2_graph_protective_exits_ignore_bull_sell_fraction() {
    let start = chrono::DateTime::parse_from_rfc3339("2019-03-04T09:00:00+09:00").unwrap().timestamp();
    let candles = [80.0, 90.0, 100.0, 110.0, 100.0].into_iter().enumerate()
        .map(|(i, price)| Candle::new(start + i as i64 * 60, price, price, price, price, if i == 0 { 7.0 } else { 1000.0 }))
        .collect::<Vec<_>>();
    let req = RunRequest {
        krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        interval: "1m".into(), market: "kr".into(), session: Some("J".into()), venue: Some("krx".into()),
        initial_capital: 1000.0,
        ..Default::default()
    };
    let session_definition = crate::session_evaluation::SessionContracts::load().unwrap()
        .session("J").unwrap().clone();
    for (rule, risk_extra, reason, expected_qty) in [
        ("trailing_stop", "  trailing_stop: {enabled: true, percent: 5}\n", "TRAILING_STOP", 10),
        ("time_window_guard", "", "TIME_WINDOW_GUARD", 10),
        ("take_profit", "  take_profit: {enabled: true, percent: 20}\n", "graph exit matched: Sell", 5),
    ] {
        let window = if rule == "time_window_guard" { ", after: '09:00', before: '09:03'" } else { "" };
        let yaml = format!("version: '1.2'\nmetadata: {{name: n1}}\nstrategy:\n  id: n1\n  position_sizing: {{basis: fixed_qty, value: 10}}\n  graph:\n    nodes:\n      - {{id: trigger, kind: trigger, data: {{trigger: bar_close}}}}\n      - {{id: entry, kind: condition, data: {{mode: expression, expression: \"volume == 7\"}}}}\n      - {{id: buy, kind: action, title: Buy, data: {{action: buy}}}}\n      - {{id: risk, kind: risk, data: {{rule: {rule}{window}}}}}\n      - {{id: sell, kind: action, title: Sell, data: {{action: sell}}}}\n    edges: [{{source: trigger, target: entry}}, {{source: entry, target: buy, branch: 'true'}}, {{source: trigger, target: risk}}, {{source: risk, target: sell, branch: 'true'}}]\nrisk:\n  regime_guard: {{enabled: true, bull_floor: 0, regime_lookback: 1, rsi_period: 1, trend_period: 1, bull_sell_fraction: 0.5}}\n{risk_extra}");
        let doc = parser::parse_yaml_str(&yaml).unwrap();
        let (_, _, mut plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
        // Isolate the graph `risk` node: drop the protection-latch trail so ② does not fire first.
        if let Some(plan) = plan.as_mut() { plan.risk.protection.trail = None; }
        let (_, stats) = super::portfolio::run_single_symbol("S", 1000.0, &candles, None, None, plan.as_ref(), None, Some(&session_definition), &req, CandleInterval::Minute(1)).unwrap();
        println!("{rule}: {:?}", stats.trades.iter().map(|t| (&t.direction, t.quantity, &t.reason)).collect::<Vec<_>>());
        let sell = stats.trades.iter().find(|t| t.direction == "Sell").unwrap_or_else(|| panic!("{rule}: no sell"));
        assert_eq!(sell.reason, reason, "{rule}");
        assert_eq!(sell.quantity, expected_qty, "{rule}");
    }
}

/// SPL-S7b U11 F04 (candle Rust replay): the indicator-reference part of F04 (indicators + entry;
/// graph/state/trading/exit/risk/watch_bot removed, as in `u2_tests::condition_f04_*`) runs through
/// the real preflight and portfolio loop; the first BUY is the first bar where the legacy DSL says
/// every entry reference condition is true.
#[test]
fn spl_s7b_f04_reference_replay() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures/F04-indicator-references.kis.yaml");
    let mut raw: serde_yaml::Value =
        serde_yaml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for key in ["builder_mode", "graph", "state", "trading", "exit"] {
        raw["strategy"].as_mapping_mut().unwrap().remove(key);
    }
    for key in ["risk", "watch_bot", "ui"] {
        raw.as_mapping_mut().unwrap().remove(key);
    }
    let doc = parser::parse_yaml_str(&serde_yaml::to_string(&raw).unwrap()).unwrap();
    let (_, _, plan) =
        prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
    let legacy = crate::strategy::conditions_from_strategy(&doc).unwrap().0.unwrap();
    let start = 1_782_864_000;
    let candles: Vec<Candle> = (0..120)
        .map(|i| {
            // Same shape as u2_tests::f04_closes: flat 50, fall 30, rise 40.
            let close = match i { 0..50 => 100.0, 50..80 => 149.0 - i as f64, _ => i as f64 - 10.0 };
            Candle::new(start + i * 60, close, close + 1.0, close - 1.0, close, 1000.0)
        })
        .collect();
    let first = (0..candles.len())
        .find(|&i| {
            legacy
                .exprs
                .iter()
                .all(|e| crate::dsl::eval_expr(e, &candles[..=i]).unwrap_or(false))
        })
        .expect("F04 entry true somewhere");
    let req = RunRequest {
        strategy_id: "f04".into(),
        krx_instruments: super::krx_tick::fixture_instruments(),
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
    let result = super::run(
        &req,
        &HashMap::from([("fixture".into(), candles)]),
        None,
        None,
        plan.as_ref(),
        None,
    )
    .unwrap();
    let buy = &result.trades[0];
    assert_eq!(buy.direction, "Buy");
    let at = chrono::DateTime::from_timestamp(start + first as i64 * 60, 0).unwrap();
    assert_eq!(buy.time, at.with_timezone(&chrono_tz::Asia::Seoul).format("%Y-%m-%dT%H:%M:%S%:z").to_string());
    println!("F04_REPLAY first_buy_bar={first} trades={}", result.trades.len());
}

/// SPL-S6 (d): Rust first error for the cross-route cases in
/// `.sol-logs/SPL/s6/first-error-cases.json` (Python/builder are compared by script).
/// Expected values record current Rust behaviour; the cross-route verdict is in the S6 report.
#[test]
fn spl_s6_first_error_cross_route() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures");
    let input: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("F15-protect-exit.json")).unwrap(),
    )
    .unwrap();
    let base = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "F15-trail-only")
        .unwrap()["document"]
        .clone();
    let cases: Vec<(&str, Value, Option<Value>)> = vec![
        ("E01", json!({"trailing_stop": {"enabled": true, "percent": "5"}}), None),
        ("E02", json!({"trailing_stop": {"enabled": true, "percent": -1}}), None),
        ("E03", json!({"trailing_stop": {"enabled": "yes", "percent": 5}}), None),
        ("E04", json!({"profit_protect": "oops"}), None),
        ("E05", json!({"trailing_stop": "oops"}), None),
        ("E06", json!({"stop_loss": 5}), None),
        ("E07", json!({"adaptive_exit": {"enabled": false}, "max_daily_buys_per_symbol": 2.5}), Some(json!({"scope": "strategy"}))),
        ("E08", json!({"max_daily_buys_per_symbol": 2.5}), Some(json!({"scope": "strategy"}))),
        ("E09", json!({"regime_guard": {"enabled": true, "regime_lookback": 2, "rsi_period": 2, "trend_period": 3}}), None),
        ("E10", json!({"regime_guard": {"enabled": false, "bull_floor": 200}}), None),
        ("E11", json!({"trailing_stop": {"enabled": true, "percent": 5, "bull_percent": true}}), None),
        ("E12", json!({"max_daily_buys_per_symbol": true}), None),
        ("E13", json!({"max_daily_buys_per_symbol": 2.0}), None),
        ("E14", json!({"profit_protect": {"enabled": true, "activation_profit_pct": null, "protect_profit_pct": 1}}), None),
        ("E15", json!({"profit_protect": {"enabled": "true", "activation_profit_pct": 5, "protect_profit_pct": 1}}), None),
        ("E16", json!({"trailing_stop": {"enabled": true, "percent": 5, "typo": 1}}), None),
        ("E17", json!({"trailing_stop": {"enabled": true, "percent": 5, "typo": 1}, "max_daily_buys_per_symbol": 0}), None),
        ("E18", json!({"trailing_stop": {"enabled": true, "percent": 5, "activation_profit_pct": -1}}), None),
    ];
    let mut observed = Vec::new();
    for (id, risk, state) in cases {
        let mut doc = base.clone();
        doc["risk"] = risk;
        if let Some(state) = state {
            doc["strategy"]["state"] = state;
        }
        let got = parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap())
            .map_err(|e| e.to_string())
            .and_then(|doc| {
                prepare_risk_strategy(&doc, &BTreeMap::new(), "5m", &Default::default(), "kr")
                    .map(|_| ())
            });
        let got = match got {
            Ok(()) => "accepted".to_string(),
            Err(e) => e.lines().next().unwrap_or_default().to_string(),
        };
        println!("S6_FIRST_ERROR|{id}|{got}");
        observed.push(got);
    }
    // S7b (0d9c2977) aligns E01/E02 and E04~E06 with Python/builder first errors,
    // resolving the S6 report's contract questions (a)/(c).
    let expected = [
        "RISK_FIELD_INVALID: risk.trailing_stop.percent",
        "RISK_FIELD_INVALID: risk.trailing_stop.percent",
        "EXECUTION_TYPE_MISMATCH: risk.trailing_stop.enabled: expected boolean",
        "EXECUTION_TYPE_MISMATCH: risk.profit_protect: expected mapping",
        "EXECUTION_TYPE_MISMATCH: risk.trailing_stop: expected mapping",
        "EXECUTION_TYPE_MISMATCH: risk.stop_loss: expected mapping",
        "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit",
        "RISK_FIELD_INVALID: risk.max_daily_buys_per_symbol",
        "RISK_FIELD_INVALID: risk.regime_guard.bull_floor",
        "RISK_FIELD_INVALID: risk.regime_guard.bull_floor",
        "RISK_FIELD_INVALID: risk.trailing_stop.bull_percent",
        "RISK_FIELD_INVALID: risk.max_daily_buys_per_symbol",
        "accepted",
        "RISK_FIELD_INVALID: risk.profit_protect.activation_profit_pct",
        "EXECUTION_TYPE_MISMATCH: risk.profit_protect.enabled: expected boolean",
        "UNKNOWN_EXECUTION_KEY: risk.trailing_stop.typo",
        "UNKNOWN_EXECUTION_KEY: risk.trailing_stop.typo",
        "RISK_FIELD_INVALID: risk.trailing_stop.activation_profit_pct",
    ];
    assert_eq!(observed, expected);
}

/// SPL-S6 U32 candidates: Rust side of the two LEAN-accepted F15-trail-only variants whose
/// generated LEAN code differs (LEAN side is code evidence until a real LEAN run, see S6 report).
#[test]
fn spl_s6_lean_candidate_variants_rust_side() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures");
    let input: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("F15-protect-exit.json")).unwrap(),
    )
    .unwrap();
    let case = input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "F15-trail-only")
        .unwrap()
        .clone();
    let doc = parser::parse_yaml_str(&serde_yaml::to_string(&case["document"]).unwrap()).unwrap();
    let session_definition = crate::session_evaluation::SessionContracts::load().unwrap()
        .session("J").unwrap().clone();
    let run = |auto_sell: bool, slippage: f64, closes: &[f64]| {
        let job = serde_json::from_value(json!({ "auto_sell": auto_sell })).unwrap();
        let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "5m", &job, "kr").unwrap();
        let plan = plan.unwrap();
        let mut req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "s6".into(),
            interval: "5m".into(),
            market: "kr".into(),
            session: Some("J".into()),
            venue: Some("krx".into()),
            initial_capital: 100_000_000.0,
            slippage,
            symbols: vec!["S1".into()],
            ..Default::default()
        };
        let candles = case["symbols"]["S1"]
            .as_array()
            .unwrap()
            .iter()
            .zip(closes)
            .map(|(bar, close)| {
                let ts = bar["ts"].as_i64().unwrap();
                req.bar_settlements
                    .insert(ts, bar["settled_at"].as_i64().unwrap());
                Candle::new(ts, *close, *close, *close, *close, bar["volume"].as_f64().unwrap())
            })
            .collect::<Vec<_>>();
        let (_, stats) = super::portfolio::run_single_symbol(
            "S1", req.initial_capital, &candles, None, None, Some(&plan), None,
            Some(&session_definition), &req,
            req.candle_interval().unwrap(),
        ).unwrap();
        stats.trace
    };
    // (1) auto_sell=false: Rust protect exit ignores auto_sell (C6) -> still PROTECT_TRAIL at bar 5.
    //     Generated LEAN gates the trailing check behind auto_sell (`... and False`) -> never sells.
    let fixture_closes = [100.0, 104.0, 110.0, 106.0, 108.0, 104.0, 103.0];
    let trace = run(false, 0.0, &fixture_closes);
    assert_eq!(trace[5]["order"]["reason"], "PROTECT_TRAIL");
    assert_eq!(trace[5]["order"]["qty"], 10);
    // (2) slippage 0.1%: Rust protect_peak = entry fill price (101 after KRX tick ceil), LEAN peak =
    //     signal close 100. Closes stay below 101: Rust line 95.95, LEAN line 95.0; close 95.5 sells in
    //     Rust only.
    let closes = [100.0, 99.0, 98.0, 97.0, 96.0, 95.5, 95.5];
    let trace = run(true, 0.001, &closes);
    for (i, row) in trace.iter().enumerate() {
        println!("S6_SLIP|{i}|close={}|peak={}|L={}|order={}", row["close"], row["protect"]["peak"], row["protect"]["L"], row["order"]);
    }
    assert_eq!(trace[0]["after"]["protect_peak"], 101.0);
    assert_eq!(trace[5]["order"]["reason"], "PROTECT_TRAIL");
}

/// SPL-S6 LEAN-vs-Rust driver (run explicitly): reads `S6_CASES` (s6_cases.py output), runs the real
/// preflight + `backtester::run` per case and writes trades by bar index to `S6_RUST_OUT`.
#[test]
#[ignore = "S6 comparison driver; needs S6_CASES and S6_RUST_OUT"]
fn spl_s6_rust_replay_driver() {
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(std::env::var("S6_CASES").unwrap()).unwrap())
            .unwrap();
    let mut out = Vec::new();
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let interval = case["interval"].as_str().unwrap();
        let overrides: BTreeMap<String, Value> =
            serde_json::from_value(case["overrides"].clone()).unwrap_or_default();
        let job = serde_json::from_value(case["job"].clone()).unwrap();
        let prepared = parser::parse_yaml_str(&serde_yaml::to_string(&case["document"]).unwrap())
            .map_err(|e| e.to_string())
            .and_then(|doc| prepare_risk_strategy(&doc, &overrides, interval, &job, "kr"));
        let plan = match prepared {
            Ok((_, _, Some(plan))) => plan,
            Ok(_) => {
                out.push(json!({"id": id, "error": "no runtime plan"}));
                continue;
            }
            Err(error) => {
                out.push(json!({"id": id, "error": error}));
                continue;
            }
        };
        let r = &case["request"];
        let mut req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: id.into(),
            symbols: vec!["S".into()],
            interval: interval.into(),
            market: case["market"].as_str().unwrap_or("kr").into(),
            session: Some(r["session"].as_str().unwrap_or(if case["market"] == "us" { "regular" } else { "J" }).into()),
            venue: Some("krx".into()),
            initial_capital: r["initial_capital"].as_f64().unwrap(),
            commission_rate: r["commission_rate"].as_f64().unwrap(),
            tax_rate: r["tax_rate"].as_f64().unwrap(),
            slippage: r["slippage"].as_f64().unwrap(),
            ..Default::default()
        };
        if let Some(instrument) = case.get("tick_instrument") {
            req.krx_instruments.insert("S".into(), serde_json::from_value(instrument.clone()).unwrap());
        }
        let mut index = HashMap::new();
        let candles = case["bars"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let ts = b["ts"].as_i64().unwrap();
                req.bar_settlements.insert(ts, b["settled_at"].as_i64().unwrap());
                let at = chrono::DateTime::from_timestamp(ts, 0).unwrap();
                index.insert(at.format("%Y-%m-%dT%H:%M:%S").to_string(), i);
                index.entry(at.format("%Y-%m-%d").to_string()).or_insert(i); // daily trade time
                let f = |k: &str| b[k].as_f64().unwrap();
                Candle::new(ts, f("o"), f("h"), f("l"), f("c"), f("v"))
            })
            .collect::<Vec<_>>();
        req.start_date = chrono::DateTime::from_timestamp(candles[0].ts, 0)
            .unwrap()
            .format("%Y-%m-%d")
            .to_string();
        req.end_date = chrono::DateTime::from_timestamp(candles[candles.len() - 1].ts, 0)
            .unwrap()
            .format("%Y-%m-%d")
            .to_string();
        if case["calendar_end_labels"] == true {
            req.bar_settlements = super::data_loader::bar_settlements(&req, &HashMap::from([("S".into(), candles.clone())])).unwrap();
            for candle in &candles { assert_eq!(req.bar_settlements[&candle.ts], candle.ts); }
        }
        // Auxiliary index series (F13): same visibility as series_loader::shift_visibility for a
        // domestic 1d index under an intraday base (label + 16h); daily base keeps the label.
        let intraday = !matches!(interval, "1d" | "1w" | "1mo" | "1y");
        let mut context = crate::graph_runtime::model::RuntimeSeriesContext {
            base_timeframe: interval.into(),
            ..Default::default()
        };
        for aux in case["aux"].as_array().into_iter().flatten() {
            let shift = if intraday && aux["timeframe"] == "1d" { 16 * 3600 } else { 0 };
            let bars = aux["bars"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| {
                    let f = |k: &str| b[k].as_f64().unwrap();
                    Candle::new(b["visible_at"].as_i64().unwrap_or(b["ts"].as_i64().unwrap() + shift), f("o"), f("h"), f("l"), f("c"), f("v"))
                })
                .collect();
            context.series.insert(
                crate::graph_runtime::model::RuntimeSeriesRef::new(
                    aux["target"].as_str().unwrap(),
                    aux["timeframe"].as_str().unwrap(),
                ),
                bars,
            );
        }
        if let Some(benchmark) = case.get("benchmark") {
            for request in crate::graph_runtime::model::collect_runtime_benchmark_requests(&plan, interval) {
                context.benchmarks.insert(request.node_id, crate::graph_runtime::model::RuntimeBenchmarkSeries {
                    requested_target: request.requested_target,
                    resolved_target: benchmark["target"].as_str().unwrap().into(),
                    timeframe: interval.into(),
                    candles: benchmark["bars"].as_array().unwrap().iter().map(|b| {
                        let f = |k: &str| b[k].as_f64().unwrap();
                        Candle::new(b["ts"].as_i64().unwrap(), f("o"), f("h"), f("l"), f("c"), f("v"))
                    }).collect(),
                });
            }
        }
        let candles_by_symbol = HashMap::from([("S".to_string(), candles)]);
        let ran = if case["aux"].is_array() || case.get("benchmark").is_some() {
            super::run_with_series(&req, &candles_by_symbol, None, None, Some(&plan), None,
                &HashMap::from([("S".to_string(), context)]))
        } else {
            super::run(&req, &candles_by_symbol, None, None, Some(&plan), None)
        };
        match ran {
            Ok(result) => {
                let trades = result
                    .trades
                    .iter()
                    .map(|t| json!({"bar": index.get(&t.time), "time": t.time,
                        "side": if t.direction == "Buy" {"BUY"} else {"SELL"},
                        "qty": t.quantity, "price": t.price, "reason": t.reason}))
                    .collect::<Vec<_>>();
                out.push(json!({"id": id, "trades": trades}));
            }
            Err(error) => out.push(json!({"id": id, "error": error.to_string()})),
        }
    }
    std::fs::write(
        std::env::var("S6_RUST_OUT").unwrap(),
        serde_json::to_vec_pretty(&out).unwrap(),
    )
    .unwrap();
    println!("S6_RUST_DRIVER cases={}", out.len());
}


#[test]
fn spl_s7af2_domestic_end_labels_no_delay_or_refusal() {
    let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let start = chrono::DateTime::parse_from_rfc3339("2026-09-04T09:00:00+09:00").unwrap().timestamp();
    // Every stored J minute: 09:01..15:20, plus the 15:30 closing print.
    let labels: Vec<_> = (1..=380).chain(std::iter::once(390)).map(|m| start + m * 60).collect();
    let candles = HashMap::from([("S".into(), labels.iter().map(|&ts|
        Candle::new(ts, 100., 100., 100., 100., 1000.)).collect())]);
    let mut req = RunRequest { symbols: vec!["S".into()], interval: "1m".into(), market: "kr".into(),
        session: Some("J".into()), venue: Some("krx".into()), initial_capital: 1000.,
        start_date: day.to_string(), end_date: day.to_string(),
        krx_instruments: super::krx_tick::fixture_instruments(), ..Default::default() };
    let doc = parser::parse_yaml_str(r#"
metadata: {name: end labels}
strategy:
  id: end-labels
  entry: {conditions: [{indicator: close, operator: greater_than, value: 0}]}
risk:
  max_daily_buys_per_symbol: 1
  entry_window: {enabled: true, allow_entry_after_hhmm: '15:20', allow_overnight: false}
  time_stop: {enabled: true, force_exit_at_hhmm: '15:30'}
"#).unwrap();
    let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "kr").unwrap();
    req.bar_settlements = super::data_loader::bar_settlements(&req, &candles).unwrap();
    assert_eq!(req.bar_settlements.len(), 381);
    for ts in &labels { assert_eq!(req.bar_settlements[ts], *ts); }
    let result = super::run(&req, &candles, None, None, plan.as_ref(), None).unwrap();
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[0].direction, "Buy");
    assert_eq!(result.trades[0].time, "2026-09-04T15:20:00+09:00");
    assert_eq!(result.trades[1].reason, "FORCE_SELL");
    assert_eq!(result.trades[1].time, "2026-09-04T15:30:00+09:00");
}

#[test]
fn degate_risk_clock_and_daily_limit_use_market_date_without_calendar() {
    let label = chrono::DateTime::parse_from_rfc3339("2026-11-30T00:00:00Z").unwrap().timestamp();
    let kr = RunRequest { interval: "1d".into(), market: "kr".into(), ..Default::default() };
    assert_eq!(super::data_loader::bar_available_at(&kr, label).unwrap(), label + 16 * 3600);
    assert_eq!(super::data_loader::bar_trading_date(&kr, label).unwrap(), "2026-11-30");
    let us = RunRequest { interval: "1mo".into(), market: "us".into(), ..Default::default() };
    let month_close = super::data_loader::bar_available_at(&us, label).unwrap();
    assert_eq!(month_close, label + 21 * 3600);
    assert_eq!(super::data_loader::bar_trading_date(&us, label).unwrap(), "2026-11-30");
    let doc = parser::parse_yaml_str(r#"
metadata: {name: clock}
strategy:
  id: clock
  position_sizing: {basis: fixed_qty, value: 1}
  entry: {conditions: [{indicator: close, operator: greater_than, value: 0}]}
  trading: {conditions: [{indicator: close, operator: greater_than, value: 0, action: scale_in, sizing_basis: fixed_quantity, sizing_value: 1}]}
risk: {max_daily_buys_per_symbol: 1}
"#).unwrap();
    let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &Default::default(), "us").unwrap();
    let mut plan = plan.unwrap();
    let req = RunRequest { market: "us".into(), session: Some("regular".into()), interval: "1m".into(),
        symbols: vec!["AAPL".into()], initial_capital: 1000., start_date: "2026-11-30".into(), end_date: "2026-11-30".into(), ..Default::default() };
    let bars = vec![Candle::new(month_close - 120,100.,100.,100.,100.,1000.),
        Candle::new(month_close - 60,100.,100.,100.,100.,1000.)];
    assert_eq!(super::data_loader::bar_available_at(&req, bars[1].ts).unwrap(), month_close);
    let (_, stats) = super::portfolio::run_single_symbol("AAPL",1000.,&bars,None,None,Some(&plan),None,Some(&crate::session_evaluation::SessionContracts::load().unwrap().session("regular").unwrap().clone()),&req,CandleInterval::Minute(1)).unwrap();
    assert_eq!(stats.trace[0]["daily_buys"], 1);
    assert_eq!(stats.trace[1]["daily_buys"], 1);
    assert_eq!(stats.trace[1]["blocked"], "DAILY_BUY_LIMIT");
    let definition = crate::session_evaluation::SessionContracts::load().unwrap().session("regular").unwrap().clone();
    let minutes = definition.local_minutes(month_close).unwrap();
    assert_eq!(minutes, 16 * 60);
    plan.risk.policy.entry_before = Some(16 * 60);
    assert!(plan.risk.policy.entry_open(minutes));
    assert!(!plan.risk.policy.entry_open(minutes + 1));
}

#[test]
fn degate_domestic_daily_path_blocks_second_buy_on_the_same_market_date() {
    // KR daily labels are UTC date labels; two rows of 2026-11-30 share one
    // trading date, so the one-buy-per-day limit blocks the second (scale-in) buy.
    let label = chrono::DateTime::parse_from_rfc3339("2026-11-30T00:00:00Z").unwrap().timestamp();
    let doc = parser::parse_yaml_str(r#"
metadata: {name: kr daily limit}
strategy:
  id: kr-daily-limit
  position_sizing: {basis: fixed_qty, value: 1}
  entry: {conditions: [{indicator: close, operator: greater_than, value: 0}]}
  trading: {conditions: [{indicator: close, operator: greater_than, value: 0, action: scale_in, sizing_basis: fixed_quantity, sizing_value: 1}]}
risk: {max_daily_buys_per_symbol: 1}
"#).unwrap();
    let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1d", &Default::default(), "kr").unwrap();
    let plan = plan.unwrap();
    let req = RunRequest { market: "kr".into(), interval: "1d".into(), venue: Some("krx".into()),
        symbols: vec!["S".into()], initial_capital: 100000., start_date: "2026-11-30".into(),
        end_date: "2026-12-01".into(), krx_instruments: super::krx_tick::fixture_instruments(), ..Default::default() };
    let bars = vec![Candle::new(label, 100., 100., 100., 100., 1000.),
        Candle::new(label + 3600, 100., 100., 100., 100., 1000.),
        Candle::new(label + 86400, 100., 100., 100., 100., 1000.)];
    assert_eq!(super::data_loader::bar_trading_date(&req, bars[1].ts).unwrap(), "2026-11-30");
    let (_, stats) = super::portfolio::run_single_symbol("S", 100000., &bars, None, None, Some(&plan), None, None, &req, CandleInterval::Daily).unwrap();
    assert_eq!(stats.trace[0]["daily_buys"], 1);
    assert_eq!(stats.trace[1]["daily_buys"], 1);
    assert_eq!(stats.trace[1]["blocked"], "DAILY_BUY_LIMIT");
    // The next market date starts a new count and is allowed again.
    assert_eq!(stats.trace[2]["daily_buys"], 1);
    assert!(stats.trace[2].get("blocked").map_or(true, |b| b.is_null()), "{:?}", stats.trace[2]);
}
