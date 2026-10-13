import assert from "node:assert/strict";
import test from "node:test";

import { INDICATORS, RUNTIME_UNSUPPORTED_INDICATOR_IDS } from "./constants";

test("indicator catalog stays aligned with runtime support", () => {
  const byId = new Map(INDICATORS.map((definition) => [definition.id, definition]));

  assert.equal(INDICATORS.length, 106);
  assert.equal(RUNTIME_UNSUPPORTED_INDICATOR_IDS.size, 0);
  for (const id of RUNTIME_UNSUPPORTED_INDICATOR_IDS) {
    assert.equal(byId.get(id)?.implemented, false, id);
  }

  for (const id of [
    "vwap",
    "std",
    "variance",
    "disparity",
    "apo",
    "midpoint",
    "cci",
    "williams_r",
    "midprice",
    "aroon",
    "donchian",
    "keltner",
    "accbands",
    "vortex",
    "pivot",
    "obv",
    "vwma",
    "eom",
    "rvi",
    "ichimoku",
    "augen",
    "volatility_ind",
    "consecutive",
  ]) {
    assert.equal(byId.get(id)?.implemented, true, id);
  }

  assert.equal(byId.get("beta")?.implemented, true);
  assert.equal(byId.get("alpha")?.implemented, true);
});

test("all 39 U36 indicators are selectable", () => {
  const selectableIds = new Set(
    INDICATORS.filter((definition) => definition.implemented !== false).map((definition) => definition.id),
  );

  for (const id of [
    "ad", "adl", "adxr", "alma", "ao", "bop", "cho", "chop", "cmf", "cmo",
    "coppock", "dema", "dpo", "fisher", "force", "frama", "hma", "kama", "kst", "kvo",
    "logr", "lwma", "mass_index", "mfi", "natr", "ppo", "regression", "schaff", "stochrsi",
    "supertrend", "t3", "tema", "trima", "trix", "tsi", "ultosc", "vidya", "wma", "zlema",
  ]) {
    assert.ok(selectableIds.has(id), id);
  }
});
