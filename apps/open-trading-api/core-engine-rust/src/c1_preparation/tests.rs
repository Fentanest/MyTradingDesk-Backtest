//! Offline requirement/observation fixtures. Actual dispatch and AST run here;
//! successful preparation is not activation of watch-bot or rollback binaries.
use super::{observation::*, requirements::*};
use crate::{
    candle::Candle,
    dsl::{self, Operand},
    graph_runtime::expression::{
        c1_checked::{self, Facts},
        ExpressionContext,
    },
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
fn emit(name: &str, v: &Value) {
    if let Ok(dir) = std::env::var("C1_PREPARATION_ARTIFACT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            std::path::Path::new(&dir).join(format!("{name}.json")),
            serde_json::to_vec_pretty(v).unwrap(),
        )
        .unwrap();
    }
}
fn fixture(name: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contracts/fixtures/c1-preparation-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}
fn candles(n: usize) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let p = 100.0 + (i % 11) as f64;
            Candle::new(
                1_800_000_000 + i as i64 * 60,
                p,
                p + 2.,
                p - 2.,
                p + 1.,
                10.,
            )
        })
        .collect()
}
fn identity(n: usize) -> SourceIdentity {
    SourceIdentity {
        market: "kr".into(),
        listing_exchange: "KRX".into(),
        symbol: format!("{n:06}"),
        venue: "J".into(),
        tr: "S3_".into(),
        source_period: "1m".into(),
        label: "interval_start".into(),
        price: "trade".into(),
    }
}
#[test]
fn c1_registry_all_existing_surfaces() {
    let a = fixture("alias-and-builder-arms.json");
    let d = fixture("surface-set-differences.json");
    assert_eq!(a["accepted_union"].as_array().unwrap().len(), 106);
    assert_eq!(d["dsl_names"].as_array().unwrap().len(), 103);
    for id in a["accepted_union"].as_array().unwrap() {
        let id = id.as_str().unwrap();
        let out = if id == "price_source" {
            "close"
        } else {
            "value"
        };
        let r = builder(id, out, &BTreeMap::new(), 0);
        assert!(r.is_ok(), "builder {id}: {r:?}");
    }
    for name in d["dsl_names"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        let params = vec![20.; 12];
        let r = native(name, &params, 0);
        assert!(r.is_ok(), "native {name}: {r:?}");
        let r = r.unwrap();
        let values = dsl::resolve_series(
            &Operand::Indicator {
                name: name.into(),
                params,
            },
            &candles(r.bars as usize + 1),
        );
        assert_eq!(values.len(), r.bars as usize + 1);
    }
    for row in fixture("registry-inputs.json").as_array().unwrap() {
        for o in row["outputs"].as_array().unwrap() {
            let id = o["case"]["label"].as_str().unwrap();
            let output = o["case"]["output"].as_str().unwrap();
            let params: BTreeMap<String, Value> =
                serde_json::from_value(o["case"]["params"].clone()).unwrap();
            let r = builder(id, output, &params, 0);
            assert!(
                !matches!(
                    r,
                    Err(Unavailable::UnsupportedRequirement | Unavailable::RegistryMissing)
                ),
                "output {id}/{output}: {r:?}"
            );
        }
    }
    assert_eq!(
        builder("not_existing", "value", &BTreeMap::new(), 0),
        Err(Unavailable::UnsupportedRequirement)
    );
    println!("C1 REG builder106 DSL103 alias38 and actual output routes checked");
}
#[test]
fn c1_requirement_boundaries_parameters_and_seed() {
    for (n, p, want) in [
        ("sma", vec![20.], 20),
        ("ema", vec![20.], 20),
        ("rsi", vec![14.], 15),
        ("macd_signal", vec![12., 26., 9.], 34),
        ("atr", vec![14.], 14),
        ("high_pullback_level", vec![20., 1., 2.5], 21),
    ] {
        let r = native(n, &p, 2).unwrap();
        assert_eq!(r.bars, want + 2);
    }
    for v in [0., -1., 1.6, f64::NAN, f64::INFINITY] {
        assert_eq!(native("sma", &[v], 0), Err(Unavailable::Parameter));
    }
    assert_eq!(native("sma", &[100000.], 0).unwrap().bars, 100000);
    assert_eq!(
        native("sma", &[100000.], 1),
        Err(Unavailable::RequirementLimit)
    );
    assert_eq!(add(u64::MAX, 1), Err(Unavailable::RequirementLimit));
    assert_eq!(mul(100000, 2), Err(Unavailable::RequirementLimit));
    assert!(native("highest_high", &[2., 0.], 0).is_ok());
    assert!(native("time_window_guard_allow_entry", &[0., 0., 0., 0.], 0).is_ok());
    assert!(native("bb_upper", &[20., 2.5], 0).is_ok());
    let epoch = candles(70);
    let mut prior = candles(40);
    for c in &mut prior {
        c.close += 1000.;
    }
    prior.extend(epoch.clone());
    let op = Operand::Indicator {
        name: "ema".into(),
        params: vec![20.],
    };
    let full = dsl::resolve_series(&op, &epoch);
    let isolated = dsl::resolve_series(&op, &prior[40..]);
    assert_eq!(full.last(), isolated.last());
    assert_ne!(full.last(), dsl::resolve_series(&op, &epoch[50..]).last());
}
fn q_candles(c: &Value) -> Vec<Candle> {
    let prices = c["prices"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>())
        .unwrap_or_else(|| vec![100.; c["n"].as_u64().unwrap() as usize]);
    prices
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            Candle::new(
                1788960000 + i as i64 * 60,
                100.,
                p.max(100.) + 1.,
                p.min(100.) - 1.,
                p,
                10.,
            )
        })
        .collect()
}
#[test]
fn c1_q1_actual_divergence_cases() {
    let cases = fixture("q1q2-cases.json");
    let mut total = 0;
    for c in cases["q1"].as_array().unwrap() {
        let family = c["family"].as_str().unwrap();
        let side = if c["bullish"].as_bool().unwrap_or(true) {
            "bull"
        } else {
            "bear"
        };
        let name = format!(
            "{}_divergence_{side}",
            if family == "stoch" {
                "stochastic"
            } else {
                family
            }
        );
        let params = c["params"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect::<Vec<_>>();
        let r = native(&name, &params, 0).unwrap();
        assert_eq!(
            r.bars,
            c["expected"]["required"].as_u64().unwrap(),
            "{}",
            c["id"]
        );
        let all = q_candles(c);
        let n = c["cursor"]
            .as_u64()
            .map(|i| i + 1)
            .unwrap_or(all.len() as u64);
        assert_eq!(n >= r.bars, c["expected"]["ready"].as_bool().unwrap());
        let actual = dsl::resolve_series(&Operand::Indicator { name, params }, &all[..n as usize]);
        let value = *actual.last().unwrap();
        if c["expected"]["raw"].is_null() {
            assert!(value.is_nan(), "{}", c["id"])
        } else {
            assert_eq!(value, c["expected"]["raw"].as_f64().unwrap(), "{}", c["id"])
        };
        total += 1;
    }
    assert_eq!(total, 20);
    assert_eq!(divergence(20, 3, 25).unwrap(), 45);
    assert_eq!(divergence(20, 3, 14).unwrap(), 34);
    assert_eq!(divergence(20, 3, 15).unwrap(), 35);
    assert_eq!(divergence(3, 3, 25).unwrap(), 7);
}
#[test]
fn c1_q2_original_cases_on_actual_checked_ast() {
    let cases = fixture("q1q2-cases.json");
    let mut total = 0;
    for c in cases["q2"].as_array().unwrap() {
        if c["source_behavior_only"].as_bool() == Some(true) {
            continue;
        }
        let cs = q_candles(c);
        let state = BTreeMap::new();
        let fund = BTreeMap::new();
        let params = c["params"]
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        let cache: HashMap<String, Vec<f64>> = c["series"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, a)| {
                        (
                            k.clone(),
                            a.as_array()
                                .unwrap()
                                .iter()
                                .map(|v| v.as_f64().unwrap_or(f64::NAN))
                                .collect(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expr = c["expr"].as_str().unwrap();
        let ctx = ExpressionContext {
            candles: &cs,
            state: &state,
            params: &params,
            indicator_series: &cache,
            fundamentals: &fund,
            cursor: cs.len() - 1,
        };
        let mut f = Facts::new(ctx.cursor);
        // The source fixture's requirement is for the whole expression; window calls
        // already compose it in the actual AST and must not add it again per leaf.
        if !expr.contains('(') {
            for k in cache
                .keys()
                .map(String::as_str)
                .chain(std::iter::once("sig"))
            {
                f.requirements
                    .insert(k.to_string(), c["requirement"].as_u64().unwrap());
            }
        }
        if expr.contains('(') && !cache.is_empty() {
            // These frozen Q2 fixtures define sig as one per-bar condition value.
            // highest adds its window in the AST. Explicit leaf registration is
            // required; the evaluator may no longer invent it from finite cache.
            assert!([
                "nested-window-current-ready",
                "nested-window-truncated-not-ready",
                "zero-window",
                "fractional-window"
            ]
            .contains(&c["id"].as_str().unwrap()));
            assert_eq!(cache.len(), 1);
            assert!(cache.contains_key("sig"));
            f.requirements.insert("sig".into(), 1);
        }
        let result = c1_checked::evaluate(&format!("bars_since({expr})"), &ctx, &f);
        match c["expected"]["outcome"].as_str().unwrap() {
            "known_hit" => assert_eq!(result, Ok(c["expected"]["offset"].clone()), "{}", c["id"]),
            "known_no_hit" => assert_eq!(result, Ok(Value::Null), "{}", c["id"]),
            "invalid_parameter" => assert_eq!(result, Err(Unavailable::Parameter), "{}", c["id"]),
            "requirement_limit" => {
                assert_eq!(result, Err(Unavailable::RequirementLimit), "{}", c["id"])
            }
            "unavailable" => assert!(result.is_err(), "{}", c["id"]),
            other => panic!("{other}"),
        };
        total += 1;
    }
    assert_eq!(total, 21);
}
#[test]
fn c1_actual_ast_unknown_inversion_and_backward_hit() {
    let cs = candles(20);
    let fundamental = BTreeMap::new();
    let state = BTreeMap::new();
    let params = BTreeMap::from([("off".into(), json!(1.6))]);
    let cache = HashMap::from([("pending".into(), vec![f64::NAN; 20])]);
    let ctx = ExpressionContext {
        candles: &cs,
        state: &state,
        params: &params,
        indicator_series: &cache,
        fundamentals: &fundamental,
        cursor: 19,
    };
    let mut facts = Facts::new(19);
    facts.requirements.insert("pending".into(), 21);
    for expr in [
        "!pending",
        "pending || true",
        "pending + 1 > 0",
        "!rising(close,21)",
        "highest(highest(close,15),15)>0",
        "close[$off]>0",
    ] {
        assert!(c1_checked::evaluate(expr, &ctx, &facts).is_err(), "{expr}");
    }
    assert_eq!(
        c1_checked::evaluate("true || pending", &ctx, &facts),
        Ok(json!(true))
    );
    assert_eq!(
        c1_checked::evaluate("bars_since(close > 0)", &ctx, &facts),
        Ok(json!(0))
    );
    assert_eq!(
        c1_checked::evaluate("bars_since(close < 0)", &ctx, &facts),
        Ok(Value::Null)
    );
    assert_eq!(
        c1_checked::evaluate("!bars_since(close < 0)", &ctx, &facts),
        Ok(json!(true))
    );
    facts.unavailable.insert(18);
    assert_eq!(
        c1_checked::evaluate("bars_since(close > 0)", &ctx, &facts),
        Ok(json!(0))
    );
    assert_eq!(
        c1_checked::evaluate("bars_since(close < 0)", &ctx, &facts),
        Err(Unavailable::ExplicitGap)
    );
    assert_eq!(
        c1_checked::evaluate("session.open>0", &ctx, &facts),
        Err(Unavailable::WindowAuthority)
    );
    facts.unavailable.clear();
    assert!(
        c1_checked::evaluate("highest(close,20)", &ctx, &facts)
            .unwrap()
            .as_f64()
            .unwrap()
            > 0.
    );
}
#[test]
fn c1_bars_since_cap_and_nested_requirement() {
    let mut cs = candles(100000);
    let fundamental = BTreeMap::new();
    let state = BTreeMap::new();
    let cache = HashMap::new();
    let ctx = ExpressionContext {
        candles: &cs,
        state: &state,
        params: &state,
        indicator_series: &cache,
        fundamentals: &fundamental,
        cursor: 99999,
    };
    let f = Facts::new(99999);
    assert_eq!(
        c1_checked::evaluate("bars_since(close < 0)", &ctx, &f),
        Ok(Value::Null)
    );
    assert_eq!(
        c1_checked::evaluate("bars_since(highest(close,2)<0)", &ctx, &f),
        Err(Unavailable::RequirementLimit)
    );
    cs.push(Candle::new(1_806_000_000, 1., 2., 1., 1., 1.));
    let ctx = ExpressionContext {
        candles: &cs,
        state: &state,
        params: &state,
        indicator_series: &cache,
        fundamentals: &fundamental,
        cursor: 100000,
    };
    let f = Facts::new(100000);
    assert_eq!(
        c1_checked::evaluate("bars_since(close < 0)", &ctx, &f),
        Err(Unavailable::RequirementLimit)
    );
}
#[test]
fn c1_revision_canonical_and_lookup_key() {
    let s = identity(1);
    let (b, r) = requirements_revision(
        &[s.clone()],
        &json!(["a", "b"]),
        &json!({"y":2,"x":1}),
        &json!(20),
    );
    let (_, same) = requirements_revision(
        &[s.clone()],
        &json!(["a", "b"]),
        &json!({"x":1,"y":2}),
        &json!(20),
    );
    assert_eq!(r, same);
    assert_ne!(
        r,
        requirements_revision(
            &[s.clone()],
            &json!(["b", "a"]),
            &json!({"x":1,"y":2}),
            &json!(20)
        )
        .1
    );
    emit(
        "R1-revision",
        &json!({"canonical_utf8":String::from_utf8(b.clone()).unwrap(),"sha256":r,"source":s}),
    );
    assert!(!String::from_utf8(b)
        .unwrap()
        .contains("requirements_revision"));
    assert!(lookup_key(&s, &r).ends_with(&r));
}
#[test]
fn c1_actual_n2_partial_singleprint_observation_pairs() {
    use crate::candle_expectations::{
        self as n2,
        tests::{engine, ordinary, MemoryCalendar},
        SlotKind, SlotOutcome,
    };
    let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let mut calendar = MemoryCalendar::default();
    for (m, v) in [("kr", "krx"), ("kr", "nxt"), ("us", "regular")] {
        calendar
            .0
            .insert((m.into(), v.into(), day), ordinary(m, v, day));
    }
    let e = engine(calendar);
    let SlotOutcome::Available { slots, .. } = e.expected_slots("J", day, "1m").unwrap() else {
        panic!("no canonical slots")
    };
    assert!(slots
        .iter()
        .any(|s| matches!(s.kind, SlotKind::SinglePrint { .. })));
    let SlotOutcome::Available { slots: nx, .. } = e.expected_slots("NX", day, "1m").unwrap()
    else {
        panic!()
    };
    assert!(nx
        .iter()
        .any(|s| matches!(s.kind, SlotKind::Partial { .. })));
    let selected = &slots[..3];
    let rows = selected
        .iter()
        .map(|s| Candle::new(s.ts, 10., 12., 9., 11., 1.))
        .collect::<Vec<_>>();
    let id = identity(0);
    let anchor = Anchor {
        first_valid_received_at_ms: selected[0].ts * 1000,
        effective_start_ms: selected[0].ts * 1000,
        source_generation: "a".repeat(64),
    };
    let r = native("sma", &[3.], 0).unwrap();
    let mut input = Observation {
        identity: &id,
        expected_identity: &id,
        anchor: Some(&anchor),
        rows: &rows,
        slots: selected,
        now: selected[2].settled_at,
        capture: "unknown",
        explicit_failures: &[],
        window_authority: false,
        generation_current: true,
    };
    let unknown = eligible(&input, &r)
        .unwrap()
        .iter()
        .map(|r| r.close)
        .collect::<Vec<_>>();
    input.capture = "partial";
    assert_eq!(
        unknown,
        eligible(&input, &r)
            .unwrap()
            .iter()
            .map(|r| r.close)
            .collect::<Vec<_>>()
    );
    assert_eq!(crate::indicators::sma(&unknown, 3).last(), Some(&11.));
    let mut session = r.clone();
    session.window_authority = true;
    assert_eq!(
        eligible(&input, &session).unwrap_err(),
        Unavailable::WindowAuthority
    );
    input.now -= 1;
    assert_eq!(eligible(&input, &r).unwrap_err(), Unavailable::Insufficient);
    input.now += 1;
    let loss = [(selected[1].ts, selected[1].ts_end)];
    input.explicit_failures = &loss;
    assert_eq!(eligible(&input, &r).unwrap_err(), Unavailable::ExplicitGap);
    input.explicit_failures = &[];
    input.anchor = None;
    assert_eq!(
        eligible(&input, &r).unwrap_err(),
        Unavailable::ObservationStartPending
    );
    for slot in nx
        .iter()
        .filter(|s| matches!(s.kind, SlotKind::Partial { .. }))
        .chain(
            slots
                .iter()
                .filter(|s| matches!(s.kind, SlotKind::SinglePrint { .. })),
        )
    {
        let rows = [Candle::new(slot.ts, 10., 12., 9., 11., 1.)];
        let anchor = Anchor {
            first_valid_received_at_ms: slot.ts * 1000,
            effective_start_ms: slot.ts * 1000,
            source_generation: "g".into(),
        };
        let one = Requirement {
            bars: 1,
            window_authority: false,
            grouped: false,
            recursive: false,
        };
        let mut i = Observation {
            identity: &id,
            expected_identity: &id,
            anchor: Some(&anchor),
            rows: &rows,
            slots: std::slice::from_ref(slot),
            now: slot.settled_at - 1,
            capture: "unknown",
            explicit_failures: &[],
            window_authority: false,
            generation_current: true,
        };
        assert!(eligible(&i, &one).is_err());
        i.now = slot.settled_at;
        assert_eq!(eligible(&i, &one).unwrap().len(), 1);
        let loss = [(slot.ts, slot.ts + 1)];
        i.explicit_failures = &loss;
        assert_eq!(eligible(&i, &one).unwrap_err(), Unavailable::ExplicitGap);
    }
    let _ = n2::MarketSession::Regular;
}
#[test]
fn c1_a0_first_trade_and_0a_absence_do_not_invent_anchor() {
    let id = identity(0);
    let raw = json!({"market":"kr","code":"000000","tr":"S3_","channel":"trade","first_valid_received_at":"2026-09-04T09:00:00.000000001+09:00","process_boot_id":"synthetic","shard_id":0,"socket_generation":1,"registration_revision":1});
    let (ns, generation) = capture_fact(&raw, &id).unwrap();
    let mut reconnect = raw.clone();
    reconnect["socket_generation"] = json!(2);
    assert_ne!(generation, capture_fact(&reconnect, &id).unwrap().1);
    let mut absent_boot = raw.clone();
    absent_boot["process_boot_id"] = Value::Null;
    assert_eq!(
        capture_fact(&absent_boot, &id),
        Err(Unavailable::ObservationStartPending)
    );
    assert_eq!(ns.rem_euclid(1_000_000_000), 1);
    let mut missing = raw.clone();
    missing["first_valid_received_at"] = Value::Null;
    assert_eq!(
        first_trade_ns(&missing, &id),
        Err(Unavailable::ObservationStartPending)
    );
    missing["channel"] = json!("quote");
    assert_eq!(first_trade_ns(&missing, &id), Err(Unavailable::Identity));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts");
    let codec = crate::intraday_evidence::Codec::new(
        &std::fs::read(root.join("intraday-evidence-v1.schema.json")).unwrap(),
        &std::fs::read(root.join("us-session-contract.json")).unwrap(),
    )
    .unwrap();
    let absent = codec.decode(None, None);
    assert_eq!(
        absent.reason.as_deref(),
        Some("old_server_or_not_supported")
    );
    assert!(absent.evidence.is_none());
    assert_eq!(
        first_trade_ns(&Value::Null, &id),
        Err(Unavailable::ObservationStartPending)
    );
}
#[test]
fn c1_actual_n2_all_registry_r_boundaries_and_bucket_authority() {
    use crate::candle_expectations::{
        tests::{engine, ordinary, MemoryCalendar},
        SlotOutcome,
    };
    let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let mut calendar = MemoryCalendar::default();
    calendar
        .0
        .insert(("kr".into(), "krx".into(), day), ordinary("kr", "krx", day));
    let e = engine(calendar);
    let SlotOutcome::Available { slots, .. } = e.expected_slots("J", day, "1m").unwrap() else {
        panic!()
    };
    let id = identity(1);
    let anchor = Anchor {
        first_valid_received_at_ms: slots[0].ts * 1000,
        effective_start_ms: slots[0].ts * 1000,
        source_generation: "source".into(),
    };
    let list = fixture("surface-set-differences.json");
    let mut checked = 0;
    for name in list["dsl_names"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        let r = native(name, &[3.; 12], 0).unwrap();
        for n in [r.bars - 1, r.bars, r.bars + 1] {
            let n = n as usize;
            let rows = slots[..n]
                .iter()
                .map(|s| Candle::new(s.ts, 10., 12., 9., 11., 1.))
                .collect::<Vec<_>>();
            let input = Observation {
                identity: &id,
                expected_identity: &id,
                anchor: Some(&anchor),
                rows: &rows,
                slots: &slots[..n],
                now: slots[n.max(1) - 1].settled_at,
                capture: "unknown",
                explicit_failures: &[],
                window_authority: true,
                generation_current: true,
            };
            let got = eligible(&input, &r);
            assert_eq!(got.is_ok(), n >= r.bars as usize, "{name}/{n}/{r:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 309);
    emit(
        "REQ-all-boundaries",
        &json!({"dsl_names":103,"per_name":["R-1","R","R+1"],"observations":checked,"authority":"actual N2 J 2026-09-04"}),
    );
    let rows = slots[..6]
        .iter()
        .map(|s| Candle::new(s.ts, 10., 12., 9., 11., 1.))
        .collect::<Vec<_>>();
    let mut input = Observation {
        identity: &id,
        expected_identity: &id,
        anchor: Some(&anchor),
        rows: &rows,
        slots: &slots[..6],
        now: slots[5].settled_at,
        capture: "partial",
        explicit_failures: &[],
        window_authority: true,
        generation_current: true,
    };
    let SlotOutcome::Available { slots: targets, .. } = e.expected_slots("J", day, "3m").unwrap()
    else {
        panic!()
    };
    let grouped = aggregate_grid(&input, &targets[..2]).unwrap();
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].volume, 3.);
    assert_eq!(
        crate::indicators::ema(&grouped.iter().map(|r| r.close).collect::<Vec<_>>(), 2)[1],
        11.
    );
    let missing = rows
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 1)
        .map(|(_, r)| r.clone())
        .collect::<Vec<_>>();
    input.rows = &missing;
    assert_eq!(
        aggregate_grid(&input, &targets[..2]),
        Err(Unavailable::Insufficient)
    );
    input.rows = &rows;
    let authority = session_values(&input, &slots[..3], Some(3)).unwrap();
    assert_eq!(authority["open"], json!(10.));
    assert_eq!(authority["turnover"], authority["value"]);
    let ctx = ExpressionContext {
        candles: &rows,
        state: &BTreeMap::new(),
        params: &BTreeMap::new(),
        indicator_series: &HashMap::new(),
        fundamentals: &BTreeMap::new(),
        cursor: 5,
    };
    let mut f = Facts::new(5);
    f.session = Some(authority);
    assert_eq!(
        c1_checked::evaluate("orb_high(3)", &ctx, &f),
        Ok(json!(12.))
    );
    assert_eq!(
        c1_checked::evaluate("orb_high(4)", &ctx, &f),
        Err(Unavailable::WindowAuthority)
    );
    input.now = slots[2].settled_at - 1;
    assert_eq!(
        session_values(&input, &slots[..3], Some(3)),
        Err(Unavailable::WindowAuthority)
    );
    input.now = slots[2].settled_at;
    input.window_authority = false;
    assert_eq!(
        session_values(&input, &slots[..3], Some(3)),
        Err(Unavailable::WindowAuthority)
    );
    let late = Anchor {
        effective_start_ms: anchor.effective_start_ms + 1,
        ..anchor.clone()
    };
    input.anchor = Some(&late);
    input.window_authority = true;
    assert_eq!(
        session_values(&input, &slots[..3], Some(3)),
        Err(Unavailable::WindowAuthority)
    );
    input.now = slots[5].settled_at;
    assert!(aggregate_grid(&input, &targets[..2])
        .unwrap()
        .iter()
        .all(|c| c.ts != targets[0].ts));
}
#[test]
fn c1_actual_us_wrap_dst_holiday_and_identity_pairs() {
    use crate::candle_expectations::CalendarState;
    use crate::candle_expectations::{
        tests::{engine, entry, ordinary, MemoryCalendar},
        SlotOutcome,
    };
    for (date, count) in [("2026-03-08", 420), ("2026-11-01", 540)] {
        let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        let mut c = MemoryCalendar::default();
        c.0.insert(
            ("us".into(), "regular".into(), day),
            ordinary("us", "regular", day),
        );
        let e = engine(c);
        let SlotOutcome::Available { slots, .. } = e.expected_slots("daytime", day, "1m").unwrap()
        else {
            panic!()
        };
        assert_eq!(slots.len(), count);
        let mut id = identity(0);
        id.market = "us".into();
        id.venue = "daytime".into();
        id.listing_exchange = "NAS".into();
        id.tr = "GSC".into();
        let a = Anchor {
            first_valid_received_at_ms: slots[0].ts * 1000 + 1,
            effective_start_ms: slots[0].ts * 1000 + 1,
            source_generation: "g".into(),
        };
        let rows = slots
            .iter()
            .map(|s| Candle::new(s.ts, 1., 2., 1., 1., 1.))
            .collect::<Vec<_>>();
        let r = Requirement {
            bars: (count - 1) as u64,
            window_authority: false,
            grouped: false,
            recursive: false,
        };
        let mut i = Observation {
            identity: &id,
            expected_identity: &id,
            anchor: Some(&a),
            rows: &rows,
            slots: &slots,
            now: slots.last().unwrap().settled_at,
            capture: "unknown",
            explicit_failures: &[],
            window_authority: false,
            generation_current: true,
        };
        assert_eq!(eligible(&i, &r).unwrap().len(), count - 1);
        let gaps = [(slots[0].ts, slots[0].ts_end)];
        i.explicit_failures = &gaps;
        assert!(eligible(&i, &r).is_ok());
        let gaps = [(slots[1].ts, slots[1].ts_end)];
        i.explicit_failures = &gaps;
        assert_eq!(eligible(&i, &r).unwrap_err(), Unavailable::ExplicitGap);
        i.explicit_failures = &[];
        i.generation_current = false;
        assert_eq!(eligible(&i, &r).unwrap_err(), Unavailable::Generation);
        i.generation_current = true;
        let mut wrong = id.clone();
        wrong.venue = "regular".into();
        i.expected_identity = &wrong;
        assert_eq!(eligible(&i, &r).unwrap_err(), Unavailable::Identity);
    }
    let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let mut c = MemoryCalendar::default();
    c.0.insert(
        ("kr".into(), "krx".into(), day),
        entry("kr", "krx", day, CalendarState::ConfirmedClosed),
    );
    assert!(matches!(
        engine(c).expected_slots("J", day, "1m").unwrap(),
        SlotOutcome::KnownClosed { .. }
    ));
}
#[test]
fn c1_actual_0a_wire_unknown_and_generation_do_not_create_start() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts");
    let codec = crate::intraday_evidence::Codec::new(
        &std::fs::read(root.join("intraday-evidence-v1.schema.json")).unwrap(),
        &std::fs::read(root.join("us-session-contract.json")).unwrap(),
    )
    .unwrap();
    let bytes =
        std::fs::read(root.join("fixtures/intraday-evidence-v1/unknown-valid.json")).unwrap();
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    let context = json!({"identity":original["identity"],"generation":original["generation"],"rows":[],"required_capabilities":[],"now_ts":1788960720});
    let decoded = codec.decode(Some(&bytes), Some(&context));
    assert_eq!(decoded.status, "unavailable");
    assert_eq!(decoded.reason.as_deref(), Some("evidence_not_available"));
    assert!(decoded.evidence.is_some());
    assert!(decoded.evidence.as_ref().unwrap()["observation"].is_null());
    let mut wire: Value = serde_json::from_slice(&bytes).unwrap();
    wire["generation"]["source"] = Value::Null;
    let raw = serde_json::to_vec(&wire).unwrap();
    let next = codec.decode(Some(&raw), Some(&context));
    assert_eq!(next.reason.as_deref(), Some("generation_changed"));
    assert!(!next.window_complete);
    assert!(next.verified_prefix_end_ts.is_none());
}
#[test]
fn c1_actual_ast_revision_binding_is_non_circular_and_ordered() {
    let cs = candles(3);
    let state = BTreeMap::new();
    let cache = HashMap::new();
    let fund = BTreeMap::new();
    let params = BTreeMap::from([("window".into(), json!(2))]);
    let ctx = ExpressionContext {
        candles: &cs,
        state: &state,
        params: &params,
        indicator_series: &cache,
        fundamentals: &fund,
        cursor: 2,
    };
    let one = c1_checked::binding("highest(close,$window)>open", &ctx).unwrap();
    let same = c1_checked::binding(" highest ( close , $window ) > open ", &ctx).unwrap();
    assert_eq!(one, same);
    let id = identity(0);
    let (bytes, revision) = requirements_revision(
        &[id.clone()],
        &one,
        &json!(params),
        &json!({"close":2,"open":1}),
    );
    let mut changed = params.clone();
    changed.insert("window".into(), json!(3));
    let altered = ExpressionContext {
        params: &changed,
        ..ctx
    };
    let two = c1_checked::binding("highest(close,$window)>open", &altered).unwrap();
    assert_ne!(one, two);
    assert_ne!(
        revision,
        requirements_revision(
            &[id.clone()],
            &two,
            &json!(changed),
            &json!({"close":3,"open":1})
        )
        .1
    );
    assert_ne!(
        one,
        c1_checked::binding("open>highest(close,$window)", &ctx).unwrap()
    );
    assert!(!String::from_utf8(bytes.clone())
        .unwrap()
        .contains("requirements_revision"));
    emit(
        "R1-actual-AST",
        &json!({"canonical_utf8":String::from_utf8(bytes).unwrap(),"requirements_revision":revision,"lookup_key":lookup_key(&id,&revision),"input":one}),
    );
}
#[test]
fn c1_all_builder_default_parameter_roles_and_explicit_bad_values() {
    let registry = fixture("registry-inputs.json");
    let mut counts = 0;
    for row in registry.as_array().unwrap() {
        let id = row["builder_labels"][0].as_str().unwrap();
        for default in row["defaults"].as_array().unwrap() {
            let key = default["parameter"].as_str().unwrap();
            if super::requirements::period_keys().contains(&key) || key == "offset_bars" {
                for bad in [json!(1.6), json!(-1), json!(true), json!("invalid")] {
                    let p = BTreeMap::from([(key.into(), bad)]);
                    assert!(builder(id, "value", &p, 0).is_err(), "{id}/{key}");
                    counts += 1;
                }
            }
        }
    }
    assert!(counts > 100);
    assert_eq!(
        builder(
            "sma",
            "value",
            &BTreeMap::from([("period".into(), json!("20"))]),
            0
        )
        .unwrap()
        .bars,
        20
    );
    assert!(builder(
        "bollinger",
        "upper",
        &BTreeMap::from([("std".into(), json!(2.5))]),
        0
    )
    .is_ok());
    assert!(builder(
        "time_window_guard",
        "value",
        &BTreeMap::from([
            ("allow_entry_after_hhmm".into(), json!(0)),
            ("allow_overnight".into(), json!(false))
        ]),
        0
    )
    .is_ok());
    assert_eq!(
        native("lower_high_count", &[1., 1.], 0),
        Err(Unavailable::Parameter)
    );
    assert_eq!(
        native("lower_high_count", &[2., 0.], 0),
        Err(Unavailable::Parameter)
    );
    assert_eq!(
        native("high_pullback_level", &[3., 0., 2.5], 0)
            .unwrap()
            .bars,
        3
    );
    emit(
        "REG-parameter-roles",
        &json!({"explicit_invalid_variants":counts,"numeric_string_preserved":true,"ratio_fraction_preserved":true,"HHMM_zero_preserved":true,"strong_offset_guard_preserved":true}),
    );
}

// Independent preparation review: an existing cached indicator without its
// requirement row is a rollout/input error, never an implicit one-bar signal.
#[test]
fn review_c1_missing_cached_indicator_requirement_is_not_one_bar() {
    let cs = candles(1);
    let empty = BTreeMap::new();
    let fundamentals = BTreeMap::new();
    let cache = HashMap::from([("sma20".to_string(), vec![101.0])]);
    let ctx = ExpressionContext {
        candles: &cs,
        state: &empty,
        params: &empty,
        indicator_series: &cache,
        fundamentals: &fundamentals,
        cursor: 0,
    };
    let facts = Facts::new(0);
    assert_eq!(
        c1_checked::evaluate("close > 0", &ctx, &facts),
        Ok(json!(true))
    );
    let mut declared = Facts::new(0);
    declared.requirements.insert("sma20".into(), 20);
    assert_eq!(
        c1_checked::evaluate("sma20 > 0", &ctx, &declared),
        Err(Unavailable::Insufficient)
    );
    let actual = c1_checked::evaluate("sma20 > 0", &ctx, &facts);
    println!("raw price control=true; declared20=Insufficient; missing requirement={actual:?}");
    assert_eq!(actual, Err(Unavailable::RegistryMissing));
}

// R1: actual AST dependency order still owns whether a missing registry row is
// consulted. No broad preflight may reject an independent known short circuit.
#[test]
fn c1_registry_missing_preserves_dependency_order_and_unsupported() {
    let cs = candles(20);
    let empty = BTreeMap::new();
    let fundamentals = BTreeMap::new();
    let cache = HashMap::from([("sma20".to_string(), vec![101.0; 20])]);
    let ctx = ExpressionContext {
        candles: &cs,
        state: &empty,
        params: &empty,
        indicator_series: &cache,
        fundamentals: &fundamentals,
        cursor: 19,
    };
    let facts = Facts::new(19);
    for expression in [
        "sma20 > 0",
        "!sma20",
        "sma20 || true",
        "sma20[1] > 0",
        "highest(sma20,2) > 0",
        "bars_since(sma20 > 0)",
    ] {
        assert_eq!(
            c1_checked::evaluate(expression, &ctx, &facts),
            Err(Unavailable::RegistryMissing),
            "{expression}"
        );
    }
    for expression in ["true || sma20 > 0", "close > 0 || sma20 > 0"] {
        assert_eq!(
            c1_checked::evaluate(expression, &ctx, &facts),
            Ok(json!(true)),
            "{expression}"
        );
    }
    assert_eq!(
        c1_checked::evaluate("false && sma20 > 0", &ctx, &facts),
        Ok(json!(false))
    );
    assert_eq!(
        c1_checked::evaluate("bars_since(close > 0 || sma20 > 0)", &ctx, &facts),
        Ok(json!(0))
    );
    assert_eq!(
        c1_checked::evaluate("not_a_supported_input > 0", &ctx, &facts),
        Err(Unavailable::UnsupportedRequirement)
    );
    assert_eq!(
        c1_checked::evaluate("not_a_supported_call(close)", &ctx, &facts),
        Err(Unavailable::UnsupportedRequirement)
    );
    let mut declared = Facts::new(19);
    declared.requirements.insert("sma20".into(), 20);
    assert_eq!(
        c1_checked::evaluate("sma20 > 0", &ctx, &declared),
        Ok(json!(true))
    );
}

mod minute_reproducibility {
    use super::super::preparation::validate_minute_reproducibility;
    use crate::graph_runtime::model::{RuntimeGraphNode, RuntimeGraphPlan};
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, HashMap};

    fn plan(indicator_id: &str, params: Value, timeframe: &str) -> RuntimeGraphPlan {
        let node = RuntimeGraphNode {
            id: "i".into(),
            kind: "indicator".into(),
            title: "i".into(),
            data: json!({"alias":"a","indicator_id":indicator_id,"params":params,
                "series_target":"self","series_timeframe":timeframe})
                .as_object().unwrap().clone(),
        };
        RuntimeGraphPlan {
            entrypoints: vec![], params: BTreeMap::new(), state_defaults: BTreeMap::new(),
            risk: Default::default(), position_sizing: None, order: None,
            nodes: HashMap::from([("i".to_string(), node)]),
            incoming: HashMap::new(), outgoing: HashMap::new(),
        }
    }
    fn check(id: &str, params: Value, timeframe: &str, interval: &str, market: &str) -> Result<(), String> {
        validate_minute_reproducibility(interval, market, None, [None, None], Some(&plan(id, params, timeframe)))
    }

    #[test]
    fn minute_strategy_rejects_unreproducible_combinations_and_daily_passes() {
        // supported minute indicators
        assert!(check("rsi", json!({"period":14}), "5m", "5m", "us").is_ok());
        assert!(check("higher_tf_ema", json!({"group_bars":5,"period":20}), "5m", "5m", "kr").is_ok());
        // recursive indicators without a convergence formula stay valid in BT (shipped presets)
        assert!(check("kama", json!({"period":10}), "5m", "5m", "kr").is_ok());
        assert!(check("sar", json!({"step":0.02,"max_step":0.2}), "5m", "5m", "kr").is_ok());
        // MAX_BARS overflow
        let err = check("ema", json!({"period":500}), "1m", "1m", "kr").unwrap_err();
        assert!(err.contains("상한"), "{err}");
        // higher_tf group longer than the shortest trading day (330 min on 1m)
        let err = check("higher_tf_ema", json!({"group_bars":400,"period":5}), "1m", "1m", "kr").unwrap_err();
        assert!(err.contains("완성되지"), "{err}");
        // the same combinations on a daily series / daily strategy stay valid
        assert!(check("kama", json!({"period":10}), "1d", "1d", "kr").is_ok());
        assert!(check("ema", json!({"period":500}), "1d", "1d", "kr").is_ok());
        assert!(check("higher_tf_ema", json!({"group_bars":400,"period":5}), "1d", "1d", "kr").is_ok());
        // a daily series inside a minute strategy keeps the daily rule (obv@1d, kama@1d)
        assert!(check("obv", json!({}), "1d", "5m", "us").is_ok());
        assert!(check("kama", json!({"period":10}), "1d", "5m", "kr").is_ok());
    }

    #[test]
    fn legacy_minute_conditions_with_session_dependent_indicators_are_rejected() {
        let legacy = |text: &str| {
            let condition = crate::dsl::parse_condition(text, crate::dsl::Logic::And).unwrap();
            validate_minute_reproducibility("5m", "kr", None, [Some(&condition), None], None)
        };
        assert!(legacy("rsi(14) < 30").is_ok());
        assert!(legacy("obv() > 0").is_err());
        assert!(validate_minute_reproducibility(
            "1d", "kr", None,
            [Some(&crate::dsl::parse_condition("obv() > 0", crate::dsl::Logic::And).unwrap()), None],
            None
        ).is_ok());
    }
}

#[test]
fn c1_investor_flow_consecutive_days_requirements_are_registered() {
    for id in ["foreign_net_buy", "inst_net_buy", "retail_net_buy"] {
        let requirement = builder(id, "consecutive_days", &BTreeMap::new(), 0)
            .unwrap_or_else(|error| panic!("{id} consecutive_days: {error:?}"));
        assert_eq!(requirement.bars, 1, "{id}");
    }
    let yaml = r#"
metadata:
  name: investor flow consecutive
strategy:
  id: investor_flow_consecutive
  indicators:
    - {id: foreign_net_buy, alias: foreign_c, params: {period: 5}, output: consecutive_days}
    - {id: inst_net_buy, alias: inst_c, params: {period: 5}, output: consecutive_days}
    - {id: retail_net_buy, alias: retail_c, params: {period: 5}, output: consecutive_days}
  entry:
    logic: AND
    conditions:
      - {indicator: foreign_c, operator: greater_than, value: 0}
"#;
    let doc = crate::parser::parse_yaml_str(yaml).unwrap();
    let plan = crate::graph_runtime::model::build_plan_from_strategy(&doc, &BTreeMap::new())
        .unwrap()
        .unwrap();
    let requirements = super::preparation::strategy_requirements("1d", [None, None], Some(&plan))
        .expect("consecutive_days must be accepted");
    assert_eq!(requirements.series("self", "1d"), 5);
}
