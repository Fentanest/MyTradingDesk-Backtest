import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { INDICATORS, RUNTIME_UNSUPPORTED_INDICATOR_IDS } from "@/generated/frontend-shared/strategy/constants";

const manifest = JSON.parse(
  readFileSync(new URL("../../../../../../../contracts/strategy/manifest.json", import.meta.url), "utf8"),
) as { ui_indicator_outputs: { id: string; outputs: string[] }[] };

test("indicator catalog matches the shared manifest and the Slice A indicators are implemented", () => {
  assert.equal(INDICATORS.length, 112);
  assert.equal(RUNTIME_UNSUPPORTED_INDICATOR_IDS.size, 0);
  for (const id of ["supertrend", "bollinger", "stochastic", "session_vwap", "volume_ema", "turnover", "foreign_net_buy", "inst_net_buy", "retail_net_buy"]) {
    const def = INDICATORS.find((item) => item.id === id);
    const expected = manifest.ui_indicator_outputs.find((item) => item.id === id);
    assert.ok(def, `${id} missing from catalog`);
    assert.ok(expected, `${id} missing from manifest`);
    assert.equal(def.implemented, true, `${id} not implemented`);
    assert.deepEqual(def.outputs.map((o) => o.id), expected.outputs, `${id} outputs differ`);
  }
});
