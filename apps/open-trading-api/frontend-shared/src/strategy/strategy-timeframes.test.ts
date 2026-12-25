import assert from "node:assert/strict";
import test from "node:test";

import {
  MINUTE_STRATEGY_TIMEFRAMES,
  STRATEGY_TIMEFRAME_OPTIONS,
  parseMinuteInterval,
} from "./strategy-timeframes";

test("MINUTE_STRATEGY_TIMEFRAMES derives the nine minute options in order", () => {
  assert.deepEqual(MINUTE_STRATEGY_TIMEFRAMES, [
    "1m",
    "3m",
    "5m",
    "10m",
    "15m",
    "30m",
    "60m",
    "120m",
    "240m",
  ]);
  const derived = STRATEGY_TIMEFRAME_OPTIONS.map((option) => option.value).filter(
    (value) => value.endsWith("m"),
  );
  assert.deepEqual(MINUTE_STRATEGY_TIMEFRAMES, derived);
});

test("parseMinuteInterval parses positive minute intervals and rejects others", () => {
  assert.equal(parseMinuteInterval("1m"), 1);
  assert.equal(parseMinuteInterval("15m"), 15);
  assert.equal(parseMinuteInterval("240m"), 240);
  assert.equal(parseMinuteInterval("240M"), 240);
  assert.equal(parseMinuteInterval("0m"), null);
  assert.equal(parseMinuteInterval("m"), null);
  assert.equal(parseMinuteInterval("1d"), null);
  assert.equal(parseMinuteInterval(" 5m"), null);
  assert.equal(parseMinuteInterval("5m "), null);
  assert.equal(parseMinuteInterval("-5m"), null);
  assert.equal(parseMinuteInterval(""), null);
  assert.equal(parseMinuteInterval(null), null);
  assert.equal(parseMinuteInterval(undefined), null);
  assert.equal(parseMinuteInterval("99999999999999999999999m"), null);
});
