import assert from "node:assert/strict";
import test from "node:test";
import { canSubmitBacktest, safeReturnPct, isValidInitialCapital, DEFAULT_INITIAL_CAPITAL } from "./bt99-guards";
import { waitForBacktestJobResult } from "./backtest";

test("safeReturnPct never yields NaN or Infinity", () => {
  assert.equal(safeReturnPct(110, 100), 10);
  for (const capital of [0, -5, NaN, Infinity]) assert.equal(safeReturnPct(100, capital), 0);
  assert.equal(safeReturnPct(NaN, 100), 0);
});

test("canSubmitBacktest requires broker and positive capital", () => {
  const ok = { activeYaml: "y", selectedId: "s", importedYaml: null, selectedStocks: ["A"], startDate: "2026-01-01", endDate: "2026-02-01", broker: "kis", initialCapital: 1000 };
  assert.equal(canSubmitBacktest(ok), true);
  assert.equal(canSubmitBacktest({ ...ok, broker: "" }), false);
  assert.equal(canSubmitBacktest({ ...ok, initialCapital: 0 }), false);
  assert.equal(canSubmitBacktest({ ...ok, initialCapital: NaN }), false);
  assert.equal(isValidInitialCapital(-1), false);
  assert.equal(DEFAULT_INITIAL_CAPITAL.us, 100_000);
});

test("waitForBacktestJobResult stops on an aborted signal without polling", async () => {
  const controller = new AbortController();
  controller.abort();
  const realFetch = globalThis.fetch;
  let calls = 0;
  globalThis.fetch = (async () => { calls++; return new Response("{}"); }) as typeof fetch;
  try {
    await assert.rejects(waitForBacktestJobResult("job", { signal: controller.signal, pollIntervalMs: 60_000 }), { name: "AbortError" });
    assert.equal(calls, 0);
  } finally { globalThis.fetch = realFetch; }
});

test("waitForBacktestJobResult aborts during the poll sleep", async () => {
  const controller = new AbortController();
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async () => new Response(JSON.stringify({ success: true, data: { state: "running", progress: 1 } }), { status: 200, headers: { "content-type": "application/json" } })) as typeof fetch;
  try {
    const pending = waitForBacktestJobResult("job", { signal: controller.signal, pollIntervalMs: 60_000, onStatus: () => setTimeout(() => controller.abort(), 0) });
    await assert.rejects(pending, { name: "AbortError" });
  } finally { globalThis.fetch = realFetch; }
});
