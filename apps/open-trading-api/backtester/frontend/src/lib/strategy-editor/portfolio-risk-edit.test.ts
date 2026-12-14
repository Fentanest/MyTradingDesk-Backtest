import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_POSITION_SIZING, DEFAULT_RISK_MANAGEMENT } from "@/generated/frontend-shared/strategy/builder-types";
import { parseYamlToBuilderState } from "@/generated/frontend-shared/strategy/yamlImporter";
import { buildYamlString, buildYamlStrategy } from "@/generated/frontend-shared/strategy/yamlSerializer";
import { riskManagementErrors } from "@/generated/frontend-shared/strategy/riskValidation";
import {
  PORTFOLIO_RISK_FIELDS,
  atrRiskSizingErrors,
  portfolioRiskValue,
  sizingBasisChange,
  toggleVolatilityTarget,
} from "./portfolio-risk-edit";

const BASE = `version: "1.2"
metadata: {name: R4}
strategy:
  id: r4_roundtrip
  indicators: [{id: sma, alias: sma_1, params: {period: 5}}]
  entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, compare_to: sma_1}]}
  exit: {logic: OR, conditions: [{indicator: close, operator: less_than, compare_to: sma_1}]}
risk:
  stop_loss: {enabled: true, percent: 5}
`;

test("편집기 값(atr_risk·변동성 목표·4대 한도)이 YAML 직렬화→재파싱에서 같은 상태로 돌아온다", () => {
  const { state } = parseYamlToBuilderState(BASE);
  const sizing = { ...(state.positionSizing ?? DEFAULT_POSITION_SIZING), enabled: true };
  const edited = {
    ...state,
    positionSizing: { ...sizing, ...sizingBasisChange(sizing, "atr_risk"), value: 0.75, atrPeriod: 10, atrMultiplier: 2.5 },
    risk: {
      ...state.risk,
      maxOpenPositions: 4,
      dailyLossLimitPct: 2.5,
      maxDrawdownLimitPct: 15,
      minCashReservePct: 10,
      volatilityTarget: { ...toggleVolatilityTarget(state.risk.volatilityTarget), targetAnnualPct: 12 },
    },
  };
  const yaml = buildYamlString(edited);
  const { state: again } = parseYamlToBuilderState(yaml);
  assert.equal(again.positionSizing?.basis, "atr_risk");
  assert.equal(again.positionSizing?.value, 0.75);
  assert.equal(again.positionSizing?.atrPeriod, 10);
  assert.equal(again.positionSizing?.atrMultiplier, 2.5);
  assert.equal(again.risk.maxOpenPositions, 4);
  assert.equal(again.risk.dailyLossLimitPct, 2.5);
  assert.equal(again.risk.maxDrawdownLimitPct, 15);
  assert.equal(again.risk.minCashReservePct, 10);
  assert.deepEqual(again.risk.volatilityTarget, { enabled: true, targetAnnualPct: 12, lookbackBars: 20, maxScale: 1 });
  assert.deepEqual(riskManagementErrors(again.risk, buildYamlStrategy(again).risk), []);
  assert.equal(buildYamlString(again), yaml);
});

test("기본 상태는 위험 한도 키를 YAML 에 만들지 않는다(opt-in)", () => {
  const { state } = parseYamlToBuilderState(BASE);
  const yaml = buildYamlString(state);
  for (const key of ["max_open_positions", "daily_loss_limit_pct", "max_drawdown_limit_pct", "min_cash_reserve_pct", "volatility_target", "atr_risk"]) {
    assert.equal(yaml.includes(key), false, key);
  }
});

test("atr_risk 전환: 기본 14·2 로 채우고 위험 %는 1 에서 시작하며 다른 기준으로 돌아가면 YAML 에서 ATR 값이 빠진다", () => {
  const equity = { ...DEFAULT_POSITION_SIZING, enabled: true, basis: "fixed_qty" as const, value: 500 };
  const toAtr = { ...equity, ...sizingBasisChange(equity, "atr_risk") };
  assert.deepEqual([toAtr.basis, toAtr.value, toAtr.atrPeriod, toAtr.atrMultiplier], ["atr_risk", 1, 14, 2]);
  const fromRiskPct = sizingBasisChange({ ...equity, basis: "risk_pct", value: 2 }, "atr_risk");
  assert.equal(fromRiskPct.value, 2);
  const back = { ...toAtr, ...sizingBasisChange(toAtr, "equity_pct") };
  assert.equal(back.atrPeriod, 14);
  const { state } = parseYamlToBuilderState(BASE);
  const yaml = buildYamlString({ ...state, positionSizing: back });
  assert.equal(yaml.includes("atr_period"), false);
});

test("atr_risk 화면 안내 오류는 검증기 규칙과 같다", () => {
  const ok = { ...DEFAULT_POSITION_SIZING, enabled: true, basis: "atr_risk" as const, value: 1 };
  assert.deepEqual(atrRiskSizingErrors(ok), []);
  assert.equal(atrRiskSizingErrors({ ...ok, value: 101 }).length, 1);
  assert.equal(atrRiskSizingErrors({ ...ok, atrPeriod: 0 }).length, 1);
  assert.equal(atrRiskSizingErrors({ ...ok, atrMultiplier: 0 }).length, 1);
  assert.deepEqual(atrRiskSizingErrors({ ...ok, enabled: false, value: 0 }), []);
});

test("변동성 목표를 켤 때 무효한 값만 기본값(15%·20봉·1배)으로 채운다", () => {
  const off = { enabled: false, targetAnnualPct: 0, lookbackBars: 2, maxScale: 0 };
  assert.deepEqual(toggleVolatilityTarget(off), { enabled: true, ...{ targetAnnualPct: 15, lookbackBars: 20, maxScale: 1 } });
  const custom = { enabled: false, targetAnnualPct: 8, lookbackBars: 30, maxScale: 0.5 };
  assert.deepEqual(toggleVolatilityTarget(custom), { ...custom, enabled: true });
  assert.equal(toggleVolatilityTarget({ ...custom, enabled: true }).enabled, false);
});

test("위험 한도 입력 범위는 검증기와 일치하고 정수 칸은 소수를 버린다", () => {
  const by = Object.fromEntries(PORTFOLIO_RISK_FIELDS.map((f) => [f.key, f]));
  assert.equal(by.maxOpenPositions.integer, true);
  assert.equal(portfolioRiskValue(true, 3.9), 3);
  assert.equal(portfolioRiskValue(false, 2.5), 2.5);
  assert.equal(portfolioRiskValue(true, null), null);
  assert.equal(DEFAULT_RISK_MANAGEMENT.minCashReservePct, null);
  assert.ok(by.minCashReservePct.min === 0 && by.minCashReservePct.max < 100);
});
