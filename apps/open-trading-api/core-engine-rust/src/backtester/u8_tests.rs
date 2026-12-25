//! F12 consumes the HTTP preflight and actual Rust portfolio replay.
use crate::{backtest_api::prepare_risk_strategy, candle::Candle, parser};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

#[test]
fn u8_f12_risk_replay_and_refusals() {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/strategy/fixtures/F12-risk-policy.backtest.json"
    ))
    .unwrap();
    let mut traces = Vec::new();
    for case in spec["cases"].as_array().unwrap() {
        let mut doc = spec["base_document"].clone();
        doc["risk"] = case["risk"].clone();
        if !case["sizing"].is_null() {
            doc["strategy"]["position_sizing"] = case["sizing"].clone();
        }
        if !case["watch_bot"].is_null() {
            doc["watch_bot"] = case["watch_bot"].clone();
        }
        let parsed = parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap());
        if let Err(error) = parsed {
            let expected = case["error"].as_str().expect("fixture parse error");
            assert_eq!(error.to_string(), expected, "{}", case["id"]);
            traces.push(json!({"id":case["id"], "error":expected}));
            continue;
        }
        let doc = parsed.unwrap();
        let job = serde_json::from_value(case.get("job").cloned().unwrap_or(json!({}))).unwrap();
        let prepared = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &job, "kr");
        if let Some(error) = case["error"].as_str() {
            assert!(prepared.unwrap_err().starts_with(error), "{}", case["id"]);
            traces.push(json!({"id":case["id"], "error":error}));
            continue;
        }
        let (_, _, plan) = prepared.unwrap();
        let plan = plan.unwrap();
        if case["id"] == "entry_window" {
            assert!(plan.risk.policy.entry_open(541));
            assert!(plan.risk.policy.entry_open(542));
            assert!(!plan.risk.policy.entry_open(540));
            assert!(!plan.risk.policy.entry_open(543));
            assert_eq!(
                plan.risk.policy.sources["entry_allowed_after_hhmm"],
                "request"
            );
        }
        if case["id"] == "request_false_zero" {
            assert_eq!(plan.risk.stop_loss_pct, None);
            assert_eq!(plan.risk.take_profit_pct, Some(0.0));
        }
        let start = spec["start_ts"].as_i64().unwrap();
        let candles = case["prices"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let p = p.as_f64().unwrap();
                Candle::new(start + i as i64 * 60, p, p, p, p, 1000.0)
            })
            .collect();
        let req = super::RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "f12".into(),
            symbols: vec!["fixture".into()],
            interval: "1m".into(),
            market: "kr".into(),
            session: Some("J".into()),
            venue: Some("krx".into()),
            start_date: "2026-07-01".into(),
            end_date: "2026-07-01".into(),
            initial_capital: 1000.0,
            ..Default::default()
        };
        let result = super::run(
            &req,
            &HashMap::from([("fixture".into(), candles)]),
            None,
            None,
            Some(&plan),
            None,
        )
        .unwrap();
        assert_eq!(serde_json::to_value(&result).unwrap()["engine"], "rust");
        let jobs = super::job_manager::JobStore::new();
        jobs.save_result("engine-field", &result);
        assert_eq!(jobs.result("engine-field").unwrap().engine, "rust");
        let expected = case["expected_trades"].as_array().unwrap();
        assert_eq!(result.trades.len(), expected.len(), "{}", case["id"]);
        for (trade, expected) in result.trades.iter().zip(expected) {
            assert_eq!(
                trade.direction,
                expected["direction"].as_str().unwrap(),
                "{}",
                case["id"]
            );
            assert_eq!(
                trade.quantity,
                expected["quantity"].as_i64().unwrap(),
                "{}",
                case["id"]
            );
            assert_eq!(
                trade.reason,
                match (case["id"].as_str().unwrap(), expected["direction"].as_str().unwrap()) {
                    ("trailing_stop" | "overlap", "Sell") => "PROTECT_TRAIL",
                    ("stop_loss" | "risk_percent", "Sell") => "STOP_LOSS",
                    ("break_even", "Sell") => "BREAK_EVEN",
                    _ => expected["reason"].as_str().unwrap(),
                },
                "{}",
                case["id"]
            );
            assert_eq!(
                trade.time,
                chrono::DateTime::from_timestamp(
                    start + expected["index"].as_i64().unwrap() * 60,
                    0
                )
                .unwrap()
                .with_timezone(&chrono_tz::Asia::Seoul)
                .format("%Y-%m-%dT%H:%M:%S%:z")
                .to_string()
            );
        }
        assert!(result.assumptions.effective_risk_policy.is_some());
        traces.push(json!({"id":case["id"], "trades":result.trades, "snapshot":result.assumptions.effective_risk_policy}));
    }
    if let Ok(dir) = std::env::var("P6_U8_TRACE_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join("rust-f12.json"),
            serde_json::to_string_pretty(&traces).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn u8_f1_wts_policy_boundary() {
    let raw = r#"{
  "metadata": {
    "name": "independent"
  },
  "strategy": {
    "id": "independent",
    "indicators": [],
    "entry": {
      "logic": "AND",
      "conditions": [
        {
          "indicator": "close",
          "operator": "greater_than",
          "value": 0
        }
      ]
    },
    "exit": {
      "logic": "OR",
      "conditions": [
        {
          "indicator": "close",
          "operator": "less_equal",
          "value": 95
        }
      ]
    }
  },
  "risk": {
    "stop_loss": {
      "enabled": true,
      "percent": 5
    },
    "trailing_stop": {
      "enabled": true,
      "percent": 5
    }
  }
}"#;
    let doc=crate::parser::parse_yaml_str(raw).unwrap();
    let job=serde_json::from_value(json!({"auto_sell":false})).unwrap();
    let (_,_,plan)=crate::backtest_api::prepare_risk_strategy(&doc,&BTreeMap::new(),"1m",&job, "kr").unwrap();
    let start=1782864000;
    let candles=vec![crate::candle::Candle::new(start,100.,100.,100.,100.,1000.),crate::candle::Candle::new(start+60,90.,90.,90.,90.,1000.)];
    let req=crate::backtester::RunRequest{krx_instruments: crate::backtester::krx_tick::fixture_instruments(),strategy_id:"review".into(),symbols:vec!["fixture".into()],interval:"1m".into(),market:"kr".into(),session:Some("J".into()),venue:Some("krx".into()),start_date:"2026-07-01".into(),end_date:"2026-07-01".into(),initial_capital:1000.,..Default::default()};
    let report=crate::backtester::run(&req,&HashMap::from([("fixture".into(),candles.clone())]),None,None,plan.as_ref(),None).unwrap();
    assert_eq!(report.trades.len(),2);
    assert_eq!(report.trades[1].reason,"PROTECT_TRAIL");
    assert_eq!(report.trades[0].direction,"Buy");
    assert_eq!(report.trades[0].quantity,10);
    let mut wts_doc=doc.clone();
    wts_doc.watch_bot=serde_json::from_value(json!({"signal_timeframe":"1m","time_window":{"force_exit_at_hhmm":"15:20","allow_overnight":false}})).ok();
    let wts_plan=crate::graph_runtime::model::build_plan_from_strategy(&wts_doc,&BTreeMap::new()).unwrap().unwrap();
    let row=crate::strategy_runtime_stock::WatchBotStockRuntime::default();
    let wts_result=crate::graph_runtime::interpreter::evaluate_graph_plan(&wts_plan,&row,&candles).unwrap();
    let mut old_behavior=wts_plan.clone();
    old_behavior.risk.policy=Default::default();
    let prior_signal=crate::graph_runtime::interpreter::evaluate_graph_plan(&old_behavior,&row,&candles).unwrap();
    assert_eq!(format!("{:?}", wts_result.action), format!("{:?}", prior_signal.action));
    assert_eq!(wts_result.reason, prior_signal.reason);
    assert_eq!(format!("{:?}", wts_result.action), "Hold");
}


// Sol r2 gap counterexample: FORCE must not inherit ordinary stop-loss pricing.
#[test]
fn u8_f2_force_gap_uses_completed_close() {
    let raw = r#"{
  "metadata": {
    "name": "independent"
  },
  "strategy": {
    "id": "independent",
    "indicators": [],
    "entry": {
      "logic": "AND",
      "conditions": [
        {
          "indicator": "close",
          "operator": "greater_than",
          "value": 0
        }
      ]
    },
    "exit": {
      "logic": "OR",
      "conditions": [
        {
          "indicator": "close",
          "operator": "less_equal",
          "value": 95
        }
      ]
    }
  },
  "risk": {
    "stop_loss": {
      "enabled": true,
      "percent": 5
    },
    "trailing_stop": {
      "enabled": true,
      "percent": 5
    }
  }
}"#;
    let doc = parser::parse_yaml_str(raw).unwrap();
    let job = serde_json::from_value(json!({"auto_sell": false, "force_exit_at_hhmm": "09:01", "allow_overnight": false})).unwrap();
    let (_, _, plan) = prepare_risk_strategy(&doc, &BTreeMap::new(), "1m", &job, "kr").unwrap();
    let start = 1782864000;
    let candles = vec![
        Candle::new(start, 100., 100., 100., 100., 1000.),
        Candle::new(start + 60, 80., 100., 80., 90., 1000.),
    ];
    let req = super::RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        strategy_id: "review".into(), symbols: vec!["fixture".into()],
        interval: "1m".into(), market: "kr".into(), session: Some("J".into()),
        venue: Some("krx".into()), start_date: "2026-07-01".into(),
        end_date: "2026-07-01".into(), initial_capital: 1000., ..Default::default()
    };
    let report = super::run(&req, &HashMap::from([("fixture".into(), candles)]),
        None, None, plan.as_ref(), None).unwrap();
    assert_eq!(report.trades.len(), 2);
    let exit = &report.trades[1];
    assert_eq!(exit.quantity, 10);
    assert_eq!(exit.reason, "FORCE_SELL");
    assert_eq!(exit.price, 90.);
}
