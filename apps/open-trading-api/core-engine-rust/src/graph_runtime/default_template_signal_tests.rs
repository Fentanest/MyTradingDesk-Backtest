//! SW-P16-F6: 기본 전략 14개가 실제 실행 경로(stage → plan → replay)에서 진입 신호를 낸다.
//!
//! 기존 `curated_default_templates_parse_validate_and_runtime_guard` 는 파싱·지원 여부만 봐서
//! 「현재 종가 > 현재 종가를 포함한 최고가」처럼 늘 거짓인 진입 조건을 놓쳤다. 템플릿마다
//! 진입이 참이 되는 합성 시계열(체결 ≥ 1)과, 같은 조건이 참이 아니어야 하는 시계열(체결 0)을
//! 하나씩 둔다 — 늘 거짓·늘 참 조건을 함께 잡는다.

use std::collections::{BTreeMap, HashMap};

use crate::candle::Candle;
use crate::graph_runtime::model::{
    build_plan_from_strategy, RuntimeSeriesContext, RuntimeSeriesRef,
};
use crate::graph_runtime::replay::replay_execute_preview_with_context;


fn orders(yaml: &str, candles: &[Candle], ctx: Option<&RuntimeSeriesContext>) -> usize {
    let strategy = crate::parser::parse_yaml_str(yaml).expect("template parses");
    let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
        .expect("plan builds")
        .expect("template has a runtime plan");
    replay_execute_preview_with_context(&plan, "TEST", candles, ctx)
        .expect("replay runs")
        .simulated_orders
}

/// 종가 목록 → 봉. 고가·저가는 종가 ±0.5 (변동 폭이 작다).
fn bars(start: i64, step: i64, closes: &[f64]) -> Vec<Candle> {
    closes
        .iter()
        .enumerate()
        .map(|(i, &c)| Candle::new(start + step * i as i64, c, c + 0.5, c - 0.5, c, 1_000.0))
        .collect()
}

fn flat(n: usize, value: f64) -> Vec<f64> {
    vec![value; n]
}

fn then(mut base: Vec<f64>, tail: &[f64]) -> Vec<f64> {
    base.extend_from_slice(tail);
    base
}

fn ramp(n: usize, from: f64, step: f64) -> Vec<f64> {
    (0..n).map(|i| from + step * i as f64).collect()
}

fn template(id: &str) -> &'static str {
    match id {
        "consecutive_moves" => {
            include_str!("../../../backtester/templates/consecutive_moves.kis.yaml")
        }
        "false_breakout" => include_str!("../../../backtester/templates/false_breakout.kis.yaml"),
        "kospi_daily_breakout_15m_scale_in" => {
            include_str!("../../../backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml")
        }
        "kospi_regime_15m_entry" => {
            include_str!("../../../backtester/templates/kospi_regime_15m_entry.kis.yaml")
        }
        "ma_divergence" => include_str!("../../../backtester/templates/ma_divergence.kis.yaml"),
        "momentum" => include_str!("../../../backtester/templates/momentum.kis.yaml"),
        "short_term_reversal" => {
            include_str!("../../../backtester/templates/short_term_reversal.kis.yaml")
        }
        "sma_crossover" => include_str!("../../../backtester/templates/sma_crossover.kis.yaml"),
        "strong_close" => include_str!("../../../backtester/templates/strong_close.kis.yaml"),
        "surge_breakout_breakeven_1m" => {
            include_str!("../../../backtester/templates/surge_breakout_breakeven_1m.kis.yaml")
        }
        "surge_breakout_trailing_1m" => {
            include_str!("../../../backtester/templates/surge_breakout_trailing_1m.kis.yaml")
        }
        "trend_filter_signal" => {
            include_str!("../../../backtester/templates/trend_filter_signal.kis.yaml")
        }
        "volatility_breakout" => {
            include_str!("../../../backtester/templates/volatility_breakout.kis.yaml")
        }
        "week52_high" => include_str!("../../../backtester/templates/week52_high.kis.yaml"),
        other => panic!("unknown template {other}"),
    }
}

#[test]
fn template_parameters_change_runtime_nodes() {
    for id in [
        "consecutive_moves",
        "false_breakout",
        "kospi_daily_breakout_15m_scale_in",
        "kospi_regime_15m_entry",
        "ma_divergence",
        "momentum",
        "short_term_reversal",
        "sma_crossover",
        "strong_close",
        "surge_breakout_breakeven_1m",
        "surge_breakout_trailing_1m",
        "trend_filter_signal",
        "volatility_breakout",
        "week52_high",
    ] {
        let strategy = crate::parser::parse_yaml_str(template(id)).expect("template parses");
        let defaults = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("default plan builds")
            .expect("template has a runtime plan");
        for (name, definition) in strategy.strategy.params.as_ref().expect("template params") {
            let default = &definition["default"];
            let alternative = definition["options"]
                .as_sequence()
                .into_iter()
                .flatten()
                .map(|option| &option["value"])
                .chain([&definition["min"], &definition["max"]])
                .find(|value| !value.is_null() && *value != default)
                .unwrap_or_else(|| panic!("{id}: no alternative for {name}"));
            let overrides =
                BTreeMap::from([(name.clone(), serde_json::to_value(alternative).unwrap())]);
            let changed = build_plan_from_strategy(&strategy, &overrides)
                .unwrap_or_else(|err| panic!("{id}: plan with overridden {name}: {err}"))
                .expect("template still has a runtime plan");

            // Compare executable nodes. The plan's parameter map changes even for unused inputs.
            assert!(
                changed.nodes.len() != defaults.nodes.len()
                    || changed.nodes.iter().any(|(key, node)| {
                        defaults
                            .nodes
                            .get(key)
                            .is_none_or(|base| base.data != node.data)
                    }),
                "{id}: {name} has no effect on runtime nodes"
            );
        }
    }
}

/// 진입 시계열에서는 체결이 생기고, 대조 시계열에서는 생기지 않는다.
fn assert_entry(id: &str, fires: &[Candle], quiet: &[Candle], ctx: Option<&RuntimeSeriesContext>) {
    assert!(
        orders(template(id), fires, ctx) >= 1,
        "{id}: entry never fires on its own scenario"
    );
    assert_eq!(
        orders(template(id), quiet, ctx),
        0,
        "{id}: entry fires on a scenario that must stay flat"
    );
}

#[test]
fn consecutive_moves_enters_after_five_up_days() {
    assert_entry(
        "consecutive_moves",
        &bars(
            0,
            crate::test_support::time::DAY,
            &then(flat(10, 100.0), &[101.0, 102.0, 103.0, 104.0, 105.0, 106.0]),
        ),
        &bars(
            0,
            crate::test_support::time::DAY,
            &then(flat(10, 100.0), &[101.0, 102.0, 101.0, 102.0, 103.0, 102.0]),
        ),
        None,
    );
}

#[test]
fn false_breakout_enters_on_a_new_twenty_day_high() {
    // 반례(Astra r2): 직전 20일 종가 100, 오늘 110 — 오늘을 포함한 최고가와 비교하면 110 > 110 은 거짓이었다.
    assert_entry(
        "false_breakout",
        &bars(0, crate::test_support::time::DAY, &then(flat(25, 100.0), &[110.0])),
        &bars(0, crate::test_support::time::DAY, &flat(26, 100.0)),
        None,
    );
}

#[test]
fn week52_high_enters_on_a_new_252_day_high() {
    assert_entry(
        "week52_high",
        &bars(0, crate::test_support::time::DAY, &then(flat(260, 100.0), &[110.0])),
        &bars(0, crate::test_support::time::DAY, &flat(261, 100.0)),
        None,
    );
}

#[test]
fn ma_divergence_enters_below_ninety_disparity() {
    assert_entry(
        "ma_divergence",
        &bars(0, crate::test_support::time::DAY, &then(flat(25, 100.0), &[85.0])),
        &bars(0, crate::test_support::time::DAY, &then(flat(25, 100.0), &[95.0])),
        None,
    );
}

#[test]
fn short_term_reversal_enters_three_percent_below_average() {
    assert_entry(
        "short_term_reversal",
        &bars(0, crate::test_support::time::DAY, &then(flat(10, 100.0), &[95.0])),
        &bars(0, crate::test_support::time::DAY, &then(flat(10, 100.0), &[99.0])),
        None,
    );
}

#[test]
fn momentum_enters_on_positive_sixty_day_return() {
    assert_entry(
        "momentum",
        &bars(0, crate::test_support::time::DAY, &ramp(70, 100.0, 0.5)),
        &bars(0, crate::test_support::time::DAY, &ramp(70, 135.0, -0.5)),
        None,
    );
}

#[test]
fn sma_crossover_enters_on_golden_cross() {
    assert_entry(
        "sma_crossover",
        &bars(0, crate::test_support::time::DAY, &then(ramp(30, 130.0, -1.0), &ramp(15, 101.0, 2.0))),
        &bars(0, crate::test_support::time::DAY, &ramp(45, 130.0, -1.0)),
        None,
    );
}

#[test]
fn strong_close_enters_when_close_sits_near_the_high() {
    let mut fires = bars(0, crate::test_support::time::DAY, &flat(5, 100.0));
    fires.push(Candle::new(5 * crate::test_support::time::DAY, 100.0, 110.0, 100.0, 109.0, 1_000.0));
    let mut quiet = bars(0, crate::test_support::time::DAY, &flat(5, 100.0));
    quiet.push(Candle::new(5 * crate::test_support::time::DAY, 105.0, 110.0, 100.0, 104.0, 1_000.0));
    // 종가 = (고가+저가)/2 인 평봉은 위치 0.5 — 매수 기준 0.8 미만.
    assert_entry("strong_close", &fires, &quiet, None);
}

#[test]
fn surge_breakout_breakeven_enters_on_a_two_percent_minute_bar() {
    assert_entry(
        "surge_breakout_breakeven_1m",
        &bars(0, 60, &then(flat(10, 100.0), &[103.0, 103.0])),
        &bars(0, 60, &then(flat(10, 100.0), &[101.0, 101.0])),
        None,
    );
}

#[test]
fn surge_breakout_trailing_enters_on_a_two_percent_minute_bar() {
    assert_entry(
        "surge_breakout_trailing_1m",
        &bars(0, 60, &then(flat(10, 100.0), &[103.0, 103.0])),
        &bars(0, 60, &then(flat(10, 100.0), &[101.0, 101.0])),
        None,
    );
}

#[test]
fn trend_filter_signal_enters_on_an_up_day_above_trend() {
    assert_entry(
        "trend_filter_signal",
        &bars(0, crate::test_support::time::DAY, &ramp(70, 100.0, 0.5)),
        &bars(0, crate::test_support::time::DAY, &ramp(70, 135.0, -0.5)),
        None,
    );
}

#[test]
fn volatility_breakout_enters_on_a_jump_after_quiet_days() {
    // 조용한 20일(변동 폭 ±0.5, 정규화 ATR ≈ 1%) 뒤 +4% → 축소 AND 돌파.
    let fires = bars(0, crate::test_support::time::DAY, &then(flat(20, 100.0), &[104.0]));
    // 변동이 큰 20일(±6, 정규화 ATR ≈ 12%) 뒤 +4% → 축소 조건이 거짓.
    let quiet: Vec<Candle> = (0..20)
        .map(|i| Candle::new(i * crate::test_support::time::DAY, 100.0, 106.0, 94.0, 100.0, 1_000.0))
        .chain(std::iter::once(Candle::new(
            20 * crate::test_support::time::DAY,
            100.0,
            104.5,
            99.5,
            104.0,
            1_000.0,
        )))
        .collect();
    assert_entry("volatility_breakout", &fires, &quiet, None);
}

fn index_context(
    base: &str,
    kospi_daily: Vec<Candle>,
    self_daily: Option<Vec<Candle>>,
) -> RuntimeSeriesContext {
    let mut series = HashMap::from([(RuntimeSeriesRef::new("kospi", "1d"), kospi_daily)]);
    if let Some(daily) = self_daily {
        series.insert(RuntimeSeriesRef::new("self", "1d"), daily);
    }
    RuntimeSeriesContext {
        base_timeframe: base.into(),
        series,
        ..Default::default()
    }
}

#[test]
fn kospi_regime_15m_entry_enters_on_a_golden_cross_in_an_up_market() {
    // 코스피 일봉 30일 상승 뒤(마지막 일봉 마감 = 15분봉 시작 전), 종목 15분봉 하락→상승 골든크로스.
    let session = 40 * crate::test_support::time::DAY;
    let minutes = bars(
        session,
        900,
        &then(ramp(25, 130.0, -1.0), &ramp(15, 106.0, 2.0)),
    );
    let up = index_context("15m", bars(0, crate::test_support::time::DAY, &ramp(30, 2_500.0, 10.0)), None);
    let down = index_context("15m", bars(0, crate::test_support::time::DAY, &ramp(30, 2_800.0, -10.0)), None);
    assert!(
        orders(template("kospi_regime_15m_entry"), &minutes, Some(&up)) >= 1,
        "kospi_regime_15m_entry: never enters"
    );
    assert_eq!(
        orders(template("kospi_regime_15m_entry"), &minutes, Some(&down)),
        0,
        "kospi_regime_15m_entry: enters in a falling market"
    );
}

#[test]
fn kospi_daily_breakout_enters_on_a_reclaim_of_the_daily_ma20_in_an_aligned_uptrend() {
    // 종목 일봉: 60일 횡보 뒤 꾸준한 상승(5>20>60>120 정배열, 60-120 이격률 확대) → 하루 -10% 로 20일선 아래 →
    // 다음 날 회복(20일선 상향 돌파). 15분봉은 하락일·회복일 두 날에 걸친다(일봉 교차는 날이 바뀌는 경계에서 판정).
    let mut daily: Vec<f64> = (0..140)
        .map(|i| {
            if i < 60 {
                100.0
            } else {
                100.0 + 2.0 * (i - 59) as f64
            }
        })
        .collect();
    let last = *daily.last().unwrap();
    daily.push(last * 0.90);
    daily.push(last * 1.01);
    let stock_daily = bars(0, crate::test_support::time::DAY, &daily);
    // 보조 일봉은 시작 시각이 현재 봉 이하인 마지막 봉으로 맞춘다(interpreter.rs aligned_source_index).
    let reclaim_day = (daily.len() as i64 - 1) * crate::test_support::time::DAY;
    let minutes: Vec<Candle> = bars(reclaim_day - crate::test_support::time::DAY, 900, &flat(8, last * 0.90))
        .into_iter()
        .chain(bars(reclaim_day, 900, &flat(8, last * 1.01)))
        .collect();
    let kospi_up = bars(0, crate::test_support::time::DAY, &ramp(daily.len(), 2_500.0, 5.0));
    let kospi_down = bars(0, crate::test_support::time::DAY, &ramp(daily.len(), 3_500.0, -5.0));
    let up = index_context("15m", kospi_up, Some(stock_daily.clone()));
    let down = index_context("15m", kospi_down, Some(stock_daily));
    let id = "kospi_daily_breakout_15m_scale_in";
    assert!(
        orders(template(id), &minutes, Some(&up)) >= 1,
        "{id}: never enters"
    );
    assert_eq!(
        orders(template(id), &minutes, Some(&down)),
        0,
        "{id}: enters while KOSPI is below its MA20"
    );
}
