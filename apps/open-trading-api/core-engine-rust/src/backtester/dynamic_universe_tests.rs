//! BT #82-B dynamic-universe regressions: point-in-time prefix invariance,
//! delisting exit, non-PIT filter / limit rejection and the `i128` identity.
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::json;

use super::dynamic_universe::{DynamicUniverseConfig, MembershipHandle, RebalanceEvent, MAX_DYNAMIC_CANDIDATES, MAX_DYNAMIC_TOP_N};
use super::{engine, portfolio, RunRequest};
use crate::candle::Candle;

fn day_ts(i: i64) -> i64 {
    chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() + i * 86_400
}

/// 45 daily bars. AAA/DDD lead early; after bar 25 the ranking reverses so any
/// look-ahead into the second half would change the earlier selections.
fn price(symbol: &str, i: i64) -> f64 {
    let late = i - 25;
    match symbol {
        "AAA" => if i < 25 { 100.0 + 2.0 * i as f64 } else { 148.0 - 3.0 * late as f64 },
        "BBB" => 100.0 + i as f64,
        "CCC" => if i < 25 { 100.0 + 0.2 * i as f64 } else { 105.0 + 5.0 * late as f64 },
        _ => 100.0 + 3.0 * i as f64,
    }
}

fn candles(delist_ddd_after: i64) -> HashMap<String, Vec<Candle>> {
    ["AAA", "BBB", "CCC", "DDD"].iter().map(|s| {
        let last = if *s == "DDD" { delist_ddd_after } else { 44 };
        let bars = (0..=last).map(|i| { let p = price(s, i); Candle::new(day_ts(i), p, p, p, p, 1e6) }).collect();
        (s.to_string(), bars)
    }).collect()
}

fn config(schedule: &str) -> DynamicUniverseConfig {
    serde_json::from_value(json!({
        "rebalance_schedule": schedule, "every_n_bars": if schedule == "every_n_bars" { json!(5) } else { json!(null) },
        "top_n": 2, "market": "us", "rank_by": "return_pct",
        "filters": {"return_days": 3, "min_price": 1.0}
    })).unwrap()
}

fn request(cfg: &DynamicUniverseConfig, end_bar: i64) -> RunRequest {
    let end = chrono::DateTime::from_timestamp(day_ts(end_bar), 0).unwrap().date_naive().to_string();
    RunRequest {
        symbols: ["AAA", "BBB", "CCC", "DDD"].map(String::from).to_vec(),
        market: "us".into(), interval: "1d".into(), start_date: "2024-01-02".into(), end_date: end,
        initial_capital: 100_000.0, portfolio_allocation: "dynamic_universe".into(),
        dynamic_universe: Some(cfg.clone()),
        // DDD is delisted after bar 19 (2024-01-21): no member afterwards.
        dynamic_membership: Some(MembershipHandle::test_only(Arc::new(|code: &str, day: chrono::NaiveDate| {
            !(code == "DDD" && day > chrono::NaiveDate::from_ymd_opt(2024, 1, 21).unwrap())
        }))),
        ..Default::default()
    }
}

fn run(cfg: &DynamicUniverseConfig, end_bar: i64, delist_after: i64) -> super::BacktestResult {
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    engine::run(&request(cfg, end_bar), &candles(delist_after).into_iter().map(|(s, c)| {
        let cut: Vec<Candle> = c.into_iter().filter(|b| b.ts <= day_ts(end_bar)).collect();
        (s, cut)
    }).collect(), Some(&buy), None, None, None).unwrap()
}

#[test]
fn prefix_truncated_run_selects_exactly_what_the_longer_run_selected_up_to_that_point() {
    for schedule in ["every_n_bars", "weekly", "monthly"] {
        let cfg = config(schedule);
        let mid = 24;
        let short = run(&cfg, mid, 19);
        let full = run(&cfg, 44, 19);
        let full_prefix: Vec<&RebalanceEvent> = full.rebalance_events.iter().filter(|e| e.ts <= day_ts(mid)).collect();
        assert!(!short.rebalance_events.is_empty(), "{schedule}");
        assert_eq!(short.rebalance_events.iter().collect::<Vec<_>>(), full_prefix, "{schedule}");
        if schedule == "every_n_bars" {
            let before = full.rebalance_events.iter().rfind(|e| e.ts <= day_ts(mid)).unwrap();
            let after = full.rebalance_events.last().unwrap();
            assert_ne!(before.selected, after.selected, "the second half must rank differently");
        }
    }
}

#[test]
fn delisted_symbol_is_removed_and_its_position_is_liquidated_by_the_terminal_policy() {
    let cfg = config("every_n_bars");
    let mut req = request(&cfg, 44);
    req.membership_evidence = vec![crate::master::PointInTimeMembershipEvidence {
        symbol: "DDD".into(), status: "verified".into(), reason: String::new(), generation: None,
        requested_start: req.start_date.clone(), requested_end: req.end_date.clone(), source: None,
        first_observed_date: None, last_observed_date: Some("2024-01-21".into()),
        terminal_position_policy: Some("liquidate_at_last_observed_close".into()),
    }];
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let result = engine::run(&req, &candles(19), Some(&buy), None, None, None).unwrap();
    let removed_at = result.rebalance_events.iter().find(|e| e.removed.contains(&"DDD".to_string())).expect("DDD removed");
    assert!(removed_at.ts > day_ts(19));
    assert!(result.rebalance_events.iter().filter(|e| e.ts > day_ts(19)).all(|e| !e.selected.contains(&"DDD".to_string())));
    assert!(result.trades.iter().any(|t| t.symbol == "DDD" && t.direction == "Buy"), "DDD was selected and bought while a member");
    assert!(result.trades.iter().any(|t| t.symbol == "DDD" && t.reason == "TERMINAL_LIQUIDATION"));
    assert!(result.open_positions.iter().all(|p| p.symbol != "DDD"));
}

#[test]
fn entries_are_gated_to_the_current_selection_and_removed_symbols_are_sold_in_full() {
    let cfg = config("every_n_bars");
    let result = run(&cfg, 44, 44);
    for trade in result.trades.iter().filter(|t| t.direction == "Buy") {
        let ts_day = trade.time.get(..10).unwrap_or_default().to_string();
        let event = result.rebalance_events.iter().rfind(|e| e.date <= ts_day).expect("a screen precedes every buy");
        assert!(event.selected.contains(&trade.symbol), "{} bought outside the universe on {ts_day}", trade.symbol);
    }
    assert!(result.trades.iter().any(|t| t.reason == "UNIVERSE_EXIT"));
    for event in &result.rebalance_events {
        let mut union: Vec<_> = event.kept.iter().chain(&event.added).cloned().collect();
        union.sort();
        let mut selected = event.selected.clone();
        selected.sort();
        assert_eq!(union, selected);
        assert!(event.selected.len() <= 2);
    }
}

#[test]
fn shared_cash_identity_holds_on_the_dynamic_ledger() {
    let cfg = config("every_n_bars");
    let mut req = request(&cfg, 44);
    req.commission_rate = 0.001;
    let data = candles(44);
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let contexts = vec![None; req.symbols.len()];
    let (outcome, events) = portfolio::run_dynamic_ledger(
        &req, &data, Some(&buy), None, None, &contexts, None, req.candle_interval().unwrap(), &cfg,
    ).unwrap();
    assert!(!events.is_empty());
    assert_eq!(outcome.audit.residual(), 0);
    assert!(outcome.audit.final_cash_units >= 0);
}

#[test]
fn missing_membership_proof_fails_closed() {
    let cfg = config("monthly");
    let mut req = request(&cfg, 10);
    req.dynamic_membership = None;
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let err = engine::run(&req, &candles(44), Some(&buy), None, None, None).unwrap_err().to_string();
    assert!(err.contains("PIT_MEMBERSHIP_UNPROVEN"), "{err}");
}

#[test]
fn config_rejects_current_snapshot_filters_unknown_fields_and_oversized_limits() {
    let base = || json!({"rebalance_schedule":"monthly","top_n":3,"market":"us","rank_by":"return_pct","filters":{"return_days":5}});
    let parse = |v: serde_json::Value| serde_json::from_value::<DynamicUniverseConfig>(v);
    assert!(parse(base()).unwrap().validate("us").is_ok());

    let mut v = base();
    v["filters"]["industry_code"] = json!("530");
    assert!(parse(v).unwrap().validate("us").unwrap_err().contains("PIT_UNSUPPORTED_FILTER"));
    let mut v = base();
    v["filters"]["min_market_cap"] = json!(1);
    assert!(parse(v).is_err(), "unknown (current-snapshot) filter field must not deserialize");

    let mut v = base();
    v["top_n"] = json!(MAX_DYNAMIC_TOP_N + 1);
    assert!(parse(v).unwrap().validate("us").unwrap_err().contains("DYNAMIC_UNIVERSE_TOP_N_LIMIT"));
    let mut v = base();
    v["candidate_symbols"] = json!((0..=MAX_DYNAMIC_CANDIDATES).map(|i| format!("S{i}")).collect::<Vec<_>>());
    assert!(parse(v).unwrap().validate("us").unwrap_err().contains("DYNAMIC_UNIVERSE_CANDIDATE_LIMIT"));
    let mut v = base();
    v["candidate_symbols"] = json!((0..MAX_DYNAMIC_CANDIDATES).map(|i| format!("S{i}")).collect::<Vec<_>>());
    assert!(parse(v).unwrap().validate("us").is_ok());

    assert!(parse(base()).unwrap().validate("kr").unwrap_err().contains("MARKET_MISMATCH"));
    let mut v = base();
    v["rebalance_schedule"] = json!("every_n_bars");
    assert!(parse(v).unwrap().validate("us").is_err(), "every_n_bars needs a period");
    let mut v = base();
    v["filters"] = json!({});
    assert!(parse(v).unwrap().validate("us").is_err(), "rank_by return_pct needs return_days");
}

#[test]
fn cancel_token_stops_a_dynamic_run() {
    let cfg = config("every_n_bars");
    let mut req = request(&cfg, 44);
    req.cancel_token = Some(Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let err = engine::run(&req, &candles(44), Some(&buy), None, None, None).unwrap_err().to_string();
    assert!(err.contains(super::BACKTEST_CANCELLED), "{err}");
}

#[test]
fn provenance_and_survivorship_note_are_recorded_in_assumptions_and_warnings() {
    use super::dynamic_universe::DynamicUniverseProvenance;
    let cfg = config("every_n_bars");
    let mut req = request(&cfg, 20);
    let note = "사용자가 직접 지정한 후보군으로만 선별했습니다. 생존 편향이 남을 수 있습니다.".to_string();
    let prov = DynamicUniverseProvenance {
        candidate_pool_source: "user_selected".into(),
        membership_basis: "us_identity_map_coords".into(),
        us_provisional_candidate_count: Some(2),
        survivorship_note: Some(note.clone()),
    };
    req.dynamic_membership = Some(MembershipHandle::with_provenance(
        Arc::new(|_, _| true),
        prov.clone(),
    ));
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let result = engine::run(&req, &candles(44), Some(&buy), None, None, None).unwrap();
    assert_eq!(result.assumptions.dynamic_universe_provenance, Some(prov));
    assert!(
        result.data_warnings.iter().any(|w| w == &note),
        "survivorship_note must appear in data_warnings: {:?}",
        result.data_warnings
    );
}

#[test]
fn bt125_sec_filing_proven_delisted_stock_rejects_pre_post_and_triggers_terminal_liquidation() {
    use crate::us_ticker_identity::{
        coords,
        identity_map::{FilingForm, IdentityMapStore, IdentityRecord, SecFilingLifecycleEvidence},
    };
    use chrono::NaiveDate;

    let temp = crate::test_temp::TestTempDir::new("bt125-pit-terminal");
    let root = temp.as_str();
    coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&coords::identity_dir(root));

    let ddd_rec = IdentityRecord::new("DDD", "NAS", Some("0004444444"), None, None, 1).unwrap();
    let aaa_rec = IdentityRecord::new("AAA", "NAS", Some("0005555555"), None, None, 1).unwrap();
    let ddd_key = ddd_rec.security_key().clone();
    store.register(ddd_rec).unwrap();
    store.register(aaa_rec).unwrap();

    // Ensure DDD has a daily file so it is NOT counted as missing price data.
    let ddd_csv = coords::by_id_csv_path(root, "D", &ddd_key).unwrap();
    crate::backfill_util::create_parent(&ddd_csv).unwrap();
    std::fs::write(&ddd_csv, b"ts,open,high,low,close,volume\n").unwrap();

    // Before applying SEC filings: both DDD and AAA are provisional.
    let (_, prov_before) =
        crate::screener::pit_membership_proof(root, false, &["DDD".into(), "AAA".into()]).unwrap();
    assert_eq!(prov_before.us_provisional_candidate_count, Some(2));

    // Apply explicit 8-A12B valid_from (2024-01-05) and Form 25-NSE valid_to (2024-01-21) to DDD.
    let valid_from = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
    let valid_to = NaiveDate::from_ymd_opt(2024, 1, 21).unwrap();
    store
        .apply_sec_filings(&[
            SecFilingLifecycleEvidence {
                cik: "0004444444".into(),
                symbol: Some("DDD".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: Some(valid_from),
                valid_to: None,
                form: FilingForm::EightA12B,
                evidence_url: "https://example.invalid/ddd-8a12b.htm".into(),
            },
            SecFilingLifecycleEvidence {
                cik: "0004444444".into(),
                symbol: Some("DDD".into()),
                series_id: None,
                exchange: Some("NAS".into()),
                valid_from: None,
                valid_to: Some(valid_to),
                form: FilingForm::TwentyFiveNse,
                evidence_url: "https://example.invalid/ddd-25nse.xml".into(),
            },
        ])
        .unwrap();

    let (membership, prov_after) =
        crate::screener::pit_membership_proof(root, false, &["DDD".into(), "AAA".into()]).unwrap();
    // DDD is now FinalProven -> provisional count drops 2 -> 1 (only AAA remains provisional).
    assert_eq!(prov_after.us_provisional_candidate_count, Some(1));
    // Pre-listing rejected, active window admitted, post-delisting rejected!
    assert!(!membership("DDD", NaiveDate::from_ymd_opt(2024, 1, 4).unwrap()));
    assert!(membership("DDD", valid_from));
    assert!(membership("DDD", valid_to));
    assert!(!membership("DDD", NaiveDate::from_ymd_opt(2024, 1, 22).unwrap()));

    // Wire the PIT membership proof into dynamic-universe backtest -> DDD is bought while listed
    // and liquidated via TERMINAL_LIQUIDATION on delisting.
    let cfg = config("every_n_bars");
    let mut req = request(&cfg, 44);
    req.dynamic_membership = Some(MembershipHandle::with_provenance(membership, prov_after));
    req.membership_evidence = vec![crate::master::PointInTimeMembershipEvidence {
        symbol: "DDD".into(),
        status: "verified".into(),
        reason: String::new(),
        generation: None,
        requested_start: req.start_date.clone(),
        requested_end: req.end_date.clone(),
        source: Some("sec_filing_proven".into()),
        first_observed_date: Some("2024-01-05".into()),
        last_observed_date: Some("2024-01-21".into()),
        terminal_position_policy: Some("liquidate_at_last_observed_close".into()),
    }];
    let buy = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
    let result = engine::run(&req, &candles(19), Some(&buy), None, None, None).unwrap();
    assert!(result.trades.iter().any(|t| t.symbol == "DDD" && t.direction == "Buy"));
    assert!(result.trades.iter().any(|t| t.symbol == "DDD" && t.reason == "TERMINAL_LIQUIDATION"));
    assert!(result.open_positions.iter().all(|p| p.symbol != "DDD"));
}
