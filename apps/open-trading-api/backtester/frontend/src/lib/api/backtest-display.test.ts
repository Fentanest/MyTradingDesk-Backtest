import test from "node:test";
import assert from "node:assert/strict";
import type { BacktestResult } from "@/types/backtest";
import { totalFeesRecorded, trackingErrorPercent, volatilityPercent } from "./backtest-display";
test("annual volatility ratio 0.2033 is 20.33 percent", () => {
  assert.equal(volatilityPercent(0.2033).toFixed(2), "20.33");
});

test("saved Rust tracking error 5.14 stays 5.14 percent; LEAN ratio is converted", () => {
  assert.equal(trackingErrorPercent(5.14, "bt-1793635200000").toFixed(2), "5.14");
  assert.equal(trackingErrorPercent(0.0514, "lean-20261103000000-12345678").toFixed(2), "5.14");
});

test("explicit engine wins over prefix; older runs keep prefix fallback", () => {
  assert.equal(trackingErrorPercent(5.14, "lean-old-looking", "rust"), 5.14);
  assert.equal(trackingErrorPercent(0.0514, "bt-old-looking", "lean").toFixed(2), "5.14");
});

test("old LEAN zero without fill costs is unrecorded; actual zero and nonzero stay numeric", () => {
  const saved = { run_id: "lean-old", metrics: { other: { total_fees: 0 } }, trades_count: 1, trades: [{}] } as BacktestResult;
  assert.equal(totalFeesRecorded(saved), false);
  assert.equal(totalFeesRecorded({ ...saved, metrics: { ...saved.metrics, other: { ...saved.metrics.other, total_fees: 776462 } } }), true);
  assert.equal(totalFeesRecorded({ ...saved, trades: [{ ...saved.trades![0], fee: 0 }] }), true);
  assert.equal(totalFeesRecorded({ ...saved, trades_count: 0, trades: [] }), true);
  assert.equal(totalFeesRecorded({ ...saved, engine: "rust" }), true);
});
