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
  const r = setAtrField(setTakeProfitBasis(DEFAULT_RISK_MANAGEMENT.takeProfit, "r_multiple"), "rMultiple", 2);
  assert.equal(r.rMultiple, 2);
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
