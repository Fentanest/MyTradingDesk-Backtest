import test from "node:test";
import assert from "node:assert/strict";
import { trackingErrorPercent, volatilityPercent } from "./backtest-display";
test("annual volatility ratio 0.2033 is 20.33 percent", () => {
  assert.equal(volatilityPercent(0.2033).toFixed(2), "20.33");
});

test("saved Rust tracking error 5.14 stays 5.14 percent; LEAN ratio is converted", () => {
  assert.equal(trackingErrorPercent(5.14, "bt-1793635200000").toFixed(2), "5.14");
  assert.equal(trackingErrorPercent(0.0514, "lean-20261103000000-12345678").toFixed(2), "5.14");
});
