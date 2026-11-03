import test from "node:test";
import assert from "node:assert/strict";
import { volatilityPercent } from "./backtest-display";
test("annual volatility ratio 0.2033 is 20.33 percent", () => {
  assert.equal(volatilityPercent(0.2033).toFixed(2), "20.33");
});
