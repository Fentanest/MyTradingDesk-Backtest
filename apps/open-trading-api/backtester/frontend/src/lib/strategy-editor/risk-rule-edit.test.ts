import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_RISK_MANAGEMENT } from "@/generated/frontend-shared/strategy/builder-types";
import {
  setAtrField,
  setStopLossBasis,
  setTakeProfitBasis,
  setTimeStopLimit,
  setTrailingBasis,
  takeProfitNeedsStopLoss,
  updateReentryCooldown,
} from "./risk-rule-edit";

test("default risk has no optional S1 keys (opening the editor adds nothing)", () => {
  const r = DEFAULT_RISK_MANAGEMENT;
  assert.equal("atrPeriod" in r.stopLoss, false);
  assert.equal("maxBars" in r.timeStop, false);
  assert.equal(r.reentryCooldown, undefined);
  assert.equal(r.maxScaleInCount, undefined);
});

test("stop-loss atr fills defaults 14/2 and leaving atr drops them", () => {
  const atr = setStopLossBasis(DEFAULT_RISK_MANAGEMENT.stopLoss, "atr");
  assert.equal(atr.atrPeriod, 14);
  assert.equal(atr.atrMultiplier, 2);
  const back = setStopLossBasis(atr, "entry_pct");
  assert.equal("atrPeriod" in back, false);
  assert.equal("atrMultiplier" in back, false);
});

test("take-profit r_multiple / atr switching cleans stale keys", () => {
  const defaultR = setTakeProfitBasis(DEFAULT_RISK_MANAGEMENT.takeProfit, "r_multiple");
  assert.equal(defaultR.rMultiple, 2);
  const r = setAtrField(defaultR, "rMultiple", 3);
  assert.equal(r.rMultiple, 3);
  const atr = setTakeProfitBasis(r, "atr");
  assert.equal("rMultiple" in atr, false);
  assert.equal(atr.atrPeriod, 14);
  assert.equal("rMultiple" in setTakeProfitBasis(r, "entry_pct"), false);
});

test("trailing high_pct removes basis; atr sets defaults", () => {
  const atr = setTrailingBasis(DEFAULT_RISK_MANAGEMENT.trailingStop, "atr");
  assert.equal(atr.basis, "atr");
  assert.equal(atr.atrMultiplier, 2);
  const back = setTrailingBasis(atr, "high_pct");
  assert.equal("basis" in back, false);
  assert.equal("atrPeriod" in back, false);
});

test("empty input removes optional keys", () => {
  const withBars = setTimeStopLimit(DEFAULT_RISK_MANAGEMENT.timeStop, "maxBars", 5);
  assert.equal(withBars.maxBars, 5);
  assert.equal("maxBars" in setTimeStopLimit(withBars, "maxBars", null), false);
});

test("reentry cooldown: bars enable it, loss-only sets after, empty clears", () => {
  const a = updateReentryCooldown(undefined, { bars: 3 });
  assert.deepEqual(a, { enabled: true, bars: 3, after: null });
  const b = updateReentryCooldown(a, { after: "loss_exit" });
  assert.equal(b?.after, "loss_exit");
  assert.equal(updateReentryCooldown(a, { bars: null }), undefined);
});

test("r_multiple take-profit without stop-loss warns", () => {
  const risk = {
    ...DEFAULT_RISK_MANAGEMENT,
    takeProfit: { ...DEFAULT_RISK_MANAGEMENT.takeProfit, enabled: true, basis: "r_multiple" as const },
    stopLoss: { ...DEFAULT_RISK_MANAGEMENT.stopLoss, enabled: false },
  };
  assert.equal(takeProfitNeedsStopLoss(risk), true);
  assert.equal(takeProfitNeedsStopLoss({ ...risk, stopLoss: { ...risk.stopLoss, enabled: true } }), false);
});

test("O1: 주문 유형 편집 — 시장가는 키를 만들지 않고, 지정가↔스톱·오프셋·유효기간이 계약을 지킨다", async () => {
  const edit = await import("./risk-rule-edit");
  assert.equal(edit.setStrategyOrderType(undefined, "market"), undefined);
  assert.equal(edit.setStrategyOrderType({ type: "limit", offset_pct: -1 }, "market"), undefined);
  const limit = edit.setStrategyOrderType(undefined, "limit");
  assert.deepEqual(limit, { type: "limit" });
  // 스톱은 0이 아닌 오프셋이 필수라 기본 오프셋을 채운다. 이미 있으면 유지한다.
  assert.deepEqual(edit.setStrategyOrderType(limit, "stop"), { type: "stop", offset_pct: edit.DEFAULT_STOP_OFFSET_PCT });
  assert.deepEqual(edit.setStrategyOrderType({ type: "limit", offset_ticks: 3 }, "stop"), { type: "stop", offset_ticks: 3 });
  // %와 틱은 함께 쓰지 않는다.
  const pct = edit.setStrategyOrderOffset(limit, "pct", -0.5);
  assert.deepEqual(pct, { type: "limit", offset_pct: -0.5 });
  assert.deepEqual(edit.setStrategyOrderOffset(pct, "ticks", 2.9), { type: "limit", offset_ticks: 2 });
  assert.deepEqual(edit.setStrategyOrderOffset(pct, "pct", null), { type: "limit" });
  assert.equal(edit.setStrategyOrderOffset(undefined, "pct", 1), undefined);
  // 유효기간: BAR 는 기본값이라 키를 지운다.
  const day = edit.setStrategyOrderTimeInForce(pct, "DAY");
  assert.deepEqual(day, { type: "limit", offset_pct: -0.5, time_in_force: "DAY" });
  assert.deepEqual(edit.setStrategyOrderTimeInForce(day, "BAR"), { type: "limit", offset_pct: -0.5 });
  assert.equal(edit.setStrategyOrderTimeInForce(undefined, "DAY"), undefined);
  assert.equal(edit.strategyOrderTypeOf(undefined), "market");
  assert.equal(edit.strategyOrderOffsetModeOf({ type: "limit", offset_ticks: 1 }), "ticks");
});
