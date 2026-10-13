import assert from "node:assert/strict";
import test from "node:test";

import {
  apiGetSharedExecution,
  clearSharedExecutionReads,
} from "./client";

test("execution account/order reads share concurrent and fresh requests", async () => {
  clearSharedExecutionReads();
  const previousFetch = globalThis.fetch;
  let calls = 0;
  globalThis.fetch = (async () => {
    calls += 1;
    await new Promise((resolve) => setTimeout(resolve, 5));
    return new Response(JSON.stringify({ status: "success", calls }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;
  try {
    const path = "/api/domestic-stock/order/pending";
    const [left, right] = await Promise.all([
      apiGetSharedExecution<{ calls: number }>(path, 8_000),
      apiGetSharedExecution<{ calls: number }>(path, 8_000),
    ]);
    const cached = await apiGetSharedExecution<{ calls: number }>(path, 8_000);
    assert.equal(calls, 1);
    assert.strictEqual(left, right);
    assert.strictEqual(left, cached);

    clearSharedExecutionReads();
    await apiGetSharedExecution(path, 8_000);
    assert.equal(calls, 2);
  } finally {
    globalThis.fetch = previousFetch;
    clearSharedExecutionReads();
  }
});

test("failed execution read is evicted instead of poisoning the cache", async () => {
  clearSharedExecutionReads();
  const previousFetch = globalThis.fetch;
  let calls = 0;
  globalThis.fetch = (async () => {
    calls += 1;
    return new Response(
      JSON.stringify(calls === 1 ? { message: "temporary" } : { status: "success" }),
      { status: calls === 1 ? 502 : 200, headers: { "content-type": "application/json" } },
    );
  }) as typeof fetch;
  try {
    const path = "/api/overseas-stock/account/inquire-nccs?OVRS_EXCG_CD=NASD";
    await assert.rejects(apiGetSharedExecution(path, 8_000));
    await apiGetSharedExecution(path, 8_000);
    assert.equal(calls, 2);
  } finally {
    globalThis.fetch = previousFetch;
    clearSharedExecutionReads();
  }
});
