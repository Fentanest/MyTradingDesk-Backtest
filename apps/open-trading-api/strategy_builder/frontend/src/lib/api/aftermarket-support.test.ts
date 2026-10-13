import assert from "node:assert/strict";
import test from "node:test";

import {
  aftermarketSupportMessage,
  decodeAftermarketSupport,
} from "./aftermarket-support";

const base = {
  schema_version: 1,
  scope: "krx_aftermarket_extension",
  fact_revision: "n18-broker-facts-20260919",
  effective_from: "20260914",
} as const;

test("n18-a1f decodes the pre-effective and effective unavailable states", () => {
  assert.deepEqual(decodeAftermarketSupport({
    ...base,
    trading_date: "20260913",
    state: "not_effective",
    reason: "before_effective_date",
  }), {
    ...base,
    trading_date: "20260913",
    state: "not_effective",
    reason: "before_effective_date",
  });
  assert.deepEqual(decodeAftermarketSupport({
    ...base,
    trading_date: "20260914",
    state: "unavailable",
    reason: "contracts_pending",
  }), {
    ...base,
    trading_date: "20260914",
    state: "unavailable",
    reason: "contracts_pending",
  });
});

test("n18-a1f treats absent or invalid sidecars as unsupported", () => {
  assert.equal(decodeAftermarketSupport(undefined), null);
  assert.equal(decodeAftermarketSupport({ ...base, trading_date: "20260230", state: "unavailable", reason: "contracts_pending" }), null);
  assert.equal(decodeAftermarketSupport({ ...base, schema_version: 2, trading_date: "20260914", state: "unavailable", reason: "contracts_pending" }), null);
  assert.equal(decodeAftermarketSupport({ ...base, trading_date: "20260914", state: "not_effective", reason: "before_effective_date" }), null);
  assert.equal(decodeAftermarketSupport({ ...base, trading_date: "20260913", state: "unavailable", reason: "contracts_pending" }), null);
  assert.equal(decodeAftermarketSupport({ ...base, trading_date: "20260914", state: "available", reason: "contracts_pending" }), null);
});

test("n18-a1f exposes the exact warning only on KRX-bearing axes", () => {
  const unsupported = decodeAftermarketSupport({
    ...base,
    trading_date: "20260914",
    state: "unavailable",
    reason: "contracts_pending",
  });
  assert.equal(aftermarketSupportMessage("J", unsupported), "KRX 애프터마켓 데이터 지원 미확인");
  assert.equal(aftermarketSupportMessage("UN", null), "KRX 애프터마켓 데이터 지원 미확인");
  assert.equal(aftermarketSupportMessage("NX", unsupported), null);
  assert.equal(aftermarketSupportMessage("J", decodeAftermarketSupport({
    ...base,
    trading_date: "20260913",
    state: "not_effective",
    reason: "before_effective_date",
  })), null);
});

test("n18-a1f validates calendar dates without the process timezone", () => {
  assert.notEqual(decodeAftermarketSupport({ ...base, trading_date: "20280229", state: "unavailable", reason: "contracts_pending" }), null);
  assert.equal(decodeAftermarketSupport({ ...base, trading_date: "20270229", state: "unavailable", reason: "contracts_pending" }), null);
});
