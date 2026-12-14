import assert from "node:assert/strict";
import test from "node:test";

import { DEFAULT_RISK_MANAGEMENT, type RiskManagement } from "./builder-types";
import { riskManagementErrors, strategyOrderBacktestOnlyNotice, strategyOrderErrors } from "./riskValidation";
import { parseYamlToBuilderState } from "./yamlImporter";
import { buildYamlStrategy, buildYamlString } from "./yamlSerializer";

test("1.2 이전 빌더 상태의 켜진 삭제 규칙은 저장·내보내기 차단 오류가 된다", () => {
  const legacy = {
    ...DEFAULT_RISK_MANAGEMENT,
    adaptiveExit: { enabled: true, activationProfitPct: 1, baseTrailPercent: 2.5, bullTrailPercent: 4 },
    regimeGuard: { ...DEFAULT_RISK_MANAGEMENT.regimeGuard, enabled: true, inhibitExitWhenBull: true, overheatRsi: 74 },
  } as unknown as RiskManagement;
  const errors = riskManagementErrors(legacy, {});
  assert.equal(errors.length, 2);
  assert.match(errors[0], /RISK_LEGACY_KEY_REMOVED: risk\.adaptive_exit/);
  assert.match(errors[1], /RISK_LEGACY_KEY_REMOVED: risk\.regime_guard\.inhibit_exit_when_bull/);
  assert.deepEqual(riskManagementErrors(DEFAULT_RISK_MANAGEMENT, {}), []);
});

test("꺼진 블록에 남아 출력되는 값도 같은 계약으로 검사한다(자기 출력 재가져오기 거부 방지)", () => {
  const source = `version: "1.2"
metadata: {name: B1}
strategy:
  id: b1
  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]
  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}
  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}
risk:
  trailing_stop: {enabled: true, percent: 3, bull_percent: 6}
  regime_guard: {enabled: true, bull_floor: 42, regime_lookback: 10, rsi_period: 14, trend_period: 20}
`;
  const { state } = parseYamlToBuilderState(source);
  state.risk.trailingStop.enabled = false;
  state.risk.regimeGuard.enabled = false;
  const errors = riskManagementErrors(state.risk, buildYamlStrategy(state).risk);
  assert.equal(errors.length, 1);
  assert.match(errors[0], /RISK_FIELD_INVALID: risk\.trailing_stop\.bull_percent/);
  state.risk.trailingStop.bullPercent = null; // 사용자가 값을 비우면 오류가 사라지고 왕복된다
  assert.deepEqual(riskManagementErrors(state.risk, buildYamlStrategy(state).risk), []);
  parseYamlToBuilderState(buildYamlString(state));
});

const S1_BASE = `version: "1.2"
metadata: {name: S1}
strategy:
  id: s1
  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]
  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}
  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}
risk:
`;

test("S1 위험·청산 확장은 가져오기·내보내기에서 손실 없이 왕복한다", () => {
  const risk = `  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: 2}
  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2.5}
  trailing_stop: {enabled: true, basis: atr, atr_period: 10, atr_multiplier: 3}
  time_stop: {enabled: false, max_bars: 20, max_days: 3}
  reentry_cooldown: {enabled: true, bars: 4, after: loss_exit}
  max_scale_in_count: 2
`;
  const { state } = parseYamlToBuilderState(S1_BASE + risk);
  const out = buildYamlStrategy(state).risk as Record<string, unknown>;
  assert.deepEqual(out.stop_loss, { enabled: true, basis: "atr", atr_period: 14, atr_multiplier: 2 });
  assert.deepEqual(out.take_profit, { enabled: true, basis: "r_multiple", r_multiple: 2.5 });
  assert.deepEqual(out.time_stop, { enabled: false, max_bars: 20, max_days: 3 });
  assert.deepEqual(out.reentry_cooldown, { enabled: true, bars: 4, after: "loss_exit" });
  assert.equal(out.max_scale_in_count, 2);
  assert.deepEqual(riskManagementErrors(state.risk, out), []);
  parseYamlToBuilderState(buildYamlString(state));
});

test("S1 확장의 잘못된 값은 RISK_FIELD_INVALID 경로로 거부한다", () => {
  const cases: Array<[string, string]> = [
    ["  stop_loss: {enabled: true, basis: atr, atr_multiplier: 2}\n", "risk.stop_loss.atr_period"],
    ["  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: 0}\n", "risk.stop_loss.atr_multiplier"],
    ["  stop_loss: {enabled: false}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n", "risk.take_profit.r_multiple"],
    ["  time_stop: {enabled: false, max_bars: 0}\n", "risk.time_stop.max_bars"],
    ["  reentry_cooldown: {enabled: true, bars: 3, after: sometimes}\n", "risk.reentry_cooldown.after"],
    ["  max_scale_in_count: 0\n", "risk.max_scale_in_count"],
    ["  break_even: {enabled: true, basis: atr, percent: 1}\n", "risk.break_even.basis"],
  ];
  for (const [risk, path] of cases) {
    assert.throws(() => parseYamlToBuilderState(S1_BASE + risk), new RegExp(`RISK_FIELD_INVALID: ${path.replace(/\./g, "\\.")}`), path);
  }
});

test("S1 기준값의 공백·대소문자는 가져오기에서 정규화되어 내보내기에서 손실되지 않는다", () => {
  const risk = `  stop_loss: {enabled: true, percent: 3}
  take_profit: {enabled: true, basis: " R_MULTIPLE ", r_multiple: 2}
  trailing_stop: {enabled: true, basis: " ATR ", atr_period: 10, atr_multiplier: 3}
`;
  const { state } = parseYamlToBuilderState(S1_BASE + risk);
  const out = JSON.parse(JSON.stringify(buildYamlStrategy(state).risk)) as Record<string, unknown>;
  assert.deepEqual(out.take_profit, { enabled: true, basis: "r_multiple", r_multiple: 2 });
  assert.deepEqual(out.trailing_stop, { enabled: true, basis: "atr", atr_period: 10, atr_multiplier: 3 });
});

// ---- BT #80 O1: strategy.order ----
const orderDoc = (order: string) => `version: "1.2"
metadata: {name: O1}
strategy:
  id: o1
${order}  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 1}]}
  exit: {logic: OR, conditions: []}
`;

const orderOf = (yamlText: string) => parseYamlToBuilderState(yamlText).state.strategyOrder;

test("order 생략은 상태에도 직렬화에도 키가 없다(기존 전략 YAML 불변)", () => {
  const { state } = parseYamlToBuilderState(orderDoc(""));
  assert.equal(state.strategyOrder, undefined);
  assert.equal("order" in buildYamlStrategy(state).strategy, true, "키는 있어도 값이 undefined 라 직렬화 문자열에는 나오지 않는다");
  assert.doesNotMatch(buildYamlString(state), /order:/);
});

test("대소문자·공백은 정규화되고 왕복해도 같다", () => {
  const order = orderOf(orderDoc('  order: {type: " LIMIT ", offset_pct: -0.5, time_in_force: " day "}\n'));
  assert.deepEqual(order, { type: "limit", offset_pct: -0.5, time_in_force: "DAY" });
  const again = parseYamlToBuilderState(buildYamlString(parseYamlToBuilderState(orderDoc('  order: {type: " LIMIT ", offset_pct: -0.5, time_in_force: " day "}\n')).state));
  assert.deepEqual(again.state.strategyOrder, order);
  assert.deepEqual(orderOf(orderDoc("  order: {type: stop, offset_ticks: 2}\n")), { type: "stop", offset_ticks: 2 });
  assert.deepEqual(orderOf(orderDoc("  order: {type: limit}\n")), { type: "limit" });
});

test("잘못된 order 는 필드 경로와 함께 거절한다", () => {
  const cases: Array<[string, string]> = [
    ["{type: market, offset_pct: 1}", "offset_pct"],
    ["{type: market, time_in_force: DAY}", "time_in_force"],
    ["{offset_ticks: 1}", "offset_ticks"],
    ["{type: limit, offset_pct: 1, offset_ticks: 1}", "offset_ticks"],
    ["{type: stop}", "offset_pct"],
    ["{type: stop, offset_pct: 0}", "offset_pct"],
    ["{type: stop, offset_ticks: 0}", "offset_ticks"],
    ["{type: limit, offset_pct: 20.5}", "offset_pct"],
    ["{type: limit, offset_ticks: 501}", "offset_ticks"],
    ["{type: limit, offset_ticks: 1.5}", "offset_ticks"],
    ["{type: ioc}", "type"],
    ["{type: limit, time_in_force: GTC}", "time_in_force"],
  ];
  for (const [order, field] of cases) {
    assert.throws(() => parseYamlToBuilderState(orderDoc(`  order: ${order}\n`)), new RegExp(`ORDER_FIELD_INVALID: strategy\\.order\\.${field}$`), order);
  }
  assert.throws(() => parseYamlToBuilderState(orderDoc("  order: {type: limit, price: 3}\n")), /UNKNOWN_EXECUTION_KEY: strategy\.order\.price/);
  assert.throws(() => parseYamlToBuilderState(orderDoc("  order: limit\n")), /EXECUTION_TYPE_MISMATCH: strategy\.order: expected mapping/);
});

test("편집기 검사와 워치봇 미지원 안내 문구", () => {
  assert.deepEqual(strategyOrderErrors(undefined), []);
  assert.deepEqual(strategyOrderErrors({ type: "limit", offset_pct: -1, time_in_force: "DAY" }), []);
  assert.match(strategyOrderErrors({ type: "stop" })[0], /ORDER_FIELD_INVALID: strategy\.order\.offset_pct/);
  assert.equal(strategyOrderBacktestOnlyNotice(undefined), null);
  assert.equal(strategyOrderBacktestOnlyNotice({ type: "market" }), null);
  assert.equal(strategyOrderBacktestOnlyNotice({ type: "limit", offset_pct: 1, time_in_force: "DAY" }), null);
  const notice = /백테스트 전용 옵션입니다\. 워치봇 실매매에서는 미지원으로 거절됩니다\./;
  assert.match(strategyOrderBacktestOnlyNotice({ type: "stop", offset_pct: 1, time_in_force: "DAY" }) ?? "", notice);
  assert.match(strategyOrderBacktestOnlyNotice({ type: "limit", offset_pct: 1 }) ?? "", notice, "BAR 생략도 BAR");
  assert.match(strategyOrderBacktestOnlyNotice({ type: "limit", offset_ticks: 2, time_in_force: "DAY" }) ?? "", notice);
});

const R2_SIZING = "  position_sizing: {basis: atr_risk, value: 1, atr_period: 14, atr_multiplier: 2}\n";
const R2_BASE = S1_BASE.replace("  id: s1\n", `  id: s1\n${R2_SIZING}`);

test("R2 포트폴리오 위험·atr_risk 사이징은 가져오기·내보내기에서 손실 없이 왕복한다", () => {
  const risk = `  max_open_positions: 3
  daily_loss_limit_pct: 2.5
  max_drawdown_limit_pct: 10
  min_cash_reserve_pct: 0
  volatility_target: {enabled: true, target_annual_pct: 12, lookback_bars: 30, max_scale: 0.5}
`;
  const { state } = parseYamlToBuilderState(R2_BASE + risk);
  assert.equal(state.positionSizing?.basis, "atr_risk");
  const built = buildYamlStrategy(state);
  assert.deepEqual(built.strategy.position_sizing, { basis: "atr_risk", value: 1, atr_period: 14, atr_multiplier: 2 });
  const out = JSON.parse(JSON.stringify(built.risk)) as Record<string, unknown>;
  assert.equal(out.max_open_positions, 3);
  assert.equal(out.min_cash_reserve_pct, 0);
  assert.deepEqual(out.volatility_target, { enabled: true, target_annual_pct: 12, lookback_bars: 30, max_scale: 0.5 });
  assert.deepEqual(riskManagementErrors(state.risk, built.risk), []);
  const again = buildYamlStrategy(parseYamlToBuilderState(buildYamlString(state)).state);
  assert.deepEqual(JSON.parse(JSON.stringify(again)), JSON.parse(JSON.stringify(built)));
});

test("R2 기본 상태(비활성·null)는 YAML 에 키를 만들지 않는다", () => {
  const { state } = parseYamlToBuilderState(S1_BASE + "  stop_loss: {enabled: true, percent: 3}\n");
  const out = JSON.parse(JSON.stringify(buildYamlStrategy(state).risk)) as Record<string, unknown>;
  for (const key of ["max_open_positions", "daily_loss_limit_pct", "max_drawdown_limit_pct", "min_cash_reserve_pct", "volatility_target"]) {
    assert.equal(key in out, false, key);
  }
  assert.equal(state.risk.volatilityTarget.enabled, false);
});

test("R2 잘못된 값은 Rust·Python 과 같은 경로로 거부한다", () => {
  const risks: Array<[string, string]> = [
    ["  max_open_positions: 0\n", "RISK_FIELD_INVALID: risk\\.max_open_positions"],
    ["  daily_loss_limit_pct: 0\n", "RISK_FIELD_INVALID: risk\\.daily_loss_limit_pct"],
    ["  max_drawdown_limit_pct: 101\n", "RISK_FIELD_INVALID: risk\\.max_drawdown_limit_pct"],
    ["  min_cash_reserve_pct: 100\n", "RISK_FIELD_INVALID: risk\\.min_cash_reserve_pct"],
    ["  volatility_target: {enabled: true, lookback_bars: 20, max_scale: 1}\n", "RISK_FIELD_INVALID: risk\\.volatility_target\\.target_annual_pct"],
    ["  volatility_target: {enabled: false, lookback_bars: 2}\n", "RISK_FIELD_INVALID: risk\\.volatility_target\\.lookback_bars"],
  ];
  for (const [risk, pattern] of risks) {
    assert.throws(() => parseYamlToBuilderState(S1_BASE + risk), new RegExp(pattern), risk);
  }
  const sizings: Array<[string, string]> = [
    ["{basis: atr_risk, value: 1, atr_multiplier: 2}", "atr_period"],
    ["{basis: atr_risk, value: 1, atr_period: 14}", "atr_multiplier"],
    ["{basis: atr_risk, value: 101, atr_period: 14, atr_multiplier: 2}", "value"],
    ["{basis: atr_risk, value: 1, atr_period: 14, atr_multiplier: 2, fixed_cash: 1000}", "fixed_cash"],
    ["{basis: equity_pct, value: 10, atr_period: 14}", "atr_period"],
  ];
  for (const [sizing, field] of sizings) {
    const yamlText = S1_BASE.replace("  id: s1\n", `  id: s1\n  position_sizing: ${sizing}\n`);
    assert.throws(() => parseYamlToBuilderState(yamlText), new RegExp(`POSITION_SIZING_INVALID: strategy\\.position_sizing\\.${field}`), sizing);
  }
});
