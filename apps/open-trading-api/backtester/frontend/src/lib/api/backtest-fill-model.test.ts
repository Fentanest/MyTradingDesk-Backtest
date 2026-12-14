import assert from "node:assert/strict";
import test from "node:test";
import {
  FILL_MODEL_OPTIONS,
  fillModelForRequest,
  fillModelResultLabel,
  restoreFillModel,
  routesToRust,
} from "./backtest-fill-model";

test("fill model options: four Korean labels, order_book disabled with reason", () => {
  assert.deepEqual(FILL_MODEL_OPTIONS.map((o) => o.label), ["종가 체결 (기본)", "다음 봉 시가 체결", "장중 고저 체결 (손절 우선)", "호가창 체결"]);
  assert.deepEqual(FILL_MODEL_OPTIONS.filter((o) => o.disabledReason).map((o) => o.value), ["order_book"]);
});

test("restore falls back to candle_close for missing, unknown or unselectable values", () => {
  assert.equal(restoreFillModel("next_bar_open"), "next_bar_open");
  assert.equal(restoreFillModel("intraday_hl"), "intraday_hl");
  for (const v of [undefined, null, "", "bogus", "order_book", 3]) assert.equal(restoreFillModel(v), "candle_close");
});

test("request guard never sends order_book", () => {
  assert.equal(fillModelForRequest("order_book"), "candle_close");
  assert.equal(fillModelForRequest("intraday_hl"), "intraday_hl");
});

test("result label maps assumptions.fill_model", () => {
  assert.equal(fillModelResultLabel("candle_close"), "종가 체결");
  assert.equal(fillModelResultLabel("next_bar_open"), "다음 봉 시가 체결");
  assert.equal(fillModelResultLabel("intraday_hl"), "장중 고저 체결");
  assert.equal(fillModelResultLabel("order_book"), "호가창 체결");
  assert.equal(fillModelResultLabel(undefined), null);
  assert.equal(fillModelResultLabel("x"), null);
});

test("Rust routing notice: non-default fill model or new risk rules in YAML", () => {
  assert.equal(routesToRust("candle_close", "risk:\n  stop_loss:\n    enabled: true\n    percent: 3\n"), false);
  assert.equal(routesToRust("next_bar_open", null), true);
  assert.equal(routesToRust("candle_close", "risk:\n  stop_loss:\n    enabled: true\n    basis: atr\n"), true);
  assert.equal(routesToRust("candle_close", "risk:\n  time_stop:\n    max_bars: 5\n"), true);
  assert.equal(routesToRust("candle_close", "risk:\n  max_scale_in_count: 2\n"), true);
});

test("Rust routing notice: strategy.order limit/stop only (market or omitted stays on the default path)", () => {
  const doc = (order: string) => `version: "1.2"\nmetadata: {name: o}\nstrategy:\n  id: o\n${order}  entry: {logic: AND, conditions: []}\n`;
  assert.equal(routesToRust("candle_close", doc("")), false);
  assert.equal(routesToRust("candle_close", doc("  order: {type: market}\n")), false);
  assert.equal(routesToRust("candle_close", doc("  order:\n    type: limit\n    offset_pct: -1\n")), true);
  assert.equal(routesToRust("candle_close", doc("  order: {type: ' STOP ', offset_ticks: 2}\n")), true);
  assert.equal(routesToRust("candle_close", "not: [valid"), false);
});
