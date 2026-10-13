import assert from "node:assert/strict";
import test from "node:test";

import {
  InvalidExecutionBrokerProviderError,
  normalizeExecutionBrokerProvider,
} from "../../types/execution";

test("unknown execution provider fails closed instead of becoming KIS", () => {
  assert.throws(
    () => normalizeExecutionBrokerProvider("damaged-provider"),
    InvalidExecutionBrokerProviderError,
  );
  assert.equal(normalizeExecutionBrokerProvider("kis"), "kis");
  assert.equal(normalizeExecutionBrokerProvider("LS"), "ls");
});
