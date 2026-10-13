import { strict as assert } from "node:assert";
import test from "node:test";

import { CANDLE_ASSETS, coverageLabel } from "./candle-ingestion";

test("status UI keeps all eight asset classes", () => {
  assert.equal(CANDLE_ASSETS.length, 8);
  assert.deepEqual(new Set(CANDLE_ASSETS).size, 8);
});

test("coverage label renders exact stored range", () => {
  assert.equal(coverageLabel(), "미적재");
  assert.match(
    coverageLabel({
      rows: 3,
      first_timestamp: 1_725_148_800,
      last_timestamp: 1_788_220_800,
      span_satisfied: true,
      internal_gap_count: 0,
      target_satisfied: true,
      missing_ranges: [],
    }),
    /^3행 · 2024-09-01 → 2026-09-01 · 목표 충족 · 내부 gap 0$/,
  );
});
