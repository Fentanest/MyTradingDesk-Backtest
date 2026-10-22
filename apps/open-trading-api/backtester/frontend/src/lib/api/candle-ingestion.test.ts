import { strict as assert } from "node:assert";
import test from "node:test";

import { CANDLE_ASSETS } from "./candle-ingestion";

test("status UI keeps all eight asset classes", () => {
  assert.equal(CANDLE_ASSETS.length, 8);
  assert.deepEqual(new Set(CANDLE_ASSETS).size, 8);
});
