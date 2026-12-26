import { strict as assert } from "node:assert";
import test from "node:test";
import { buildSnapshot, isBacktestSafe, runScreener, type ScreenerResult } from "./universes";

const result = (kind: ScreenerResult["kind"]): ScreenerResult => ({
  kind, market: "kr", as_of: kind === "static_pit" ? "2024-01-02" : null, matched_count: 1, warnings: [],
  symbols: [{ code: "005930", name: "삼성전자", exchange: "KOSPI", exchange_name: "KOSPI", metrics: { close: 1 } }],
});

test("snapshot follows the shared schema and marks only PIT results as PIT eligible", () => {
  const pit = buildSnapshot("pit-1", " KR ", result("static_pit"), { preset: "collection-targets" }, new Date("2026-12-13T00:00:00Z"));
  assert.equal(pit.schema_version, "1.0");
  assert.equal(pit.name, "KR");
  assert.equal(pit.source?.pit_eligible, true);
  assert.equal(pit.source?.preset, "collection-targets");
  assert.deepEqual(pit.symbols[0], { code: "005930", name: "삼성전자", exchange: "KOSPI", exchange_name: "KOSPI" });
  assert.equal("metrics" in pit.symbols[0], false);
  const current = buildSnapshot("cur-1", "", result("current_snapshot"), {});
  assert.equal(current.source?.pit_eligible, false);
  assert.equal(current.as_of, null);
  assert.equal(isBacktestSafe(current.kind), false);
  assert.equal(isBacktestSafe(pit.kind), true);
});

test("snapshot rejects unsafe ids and empty results", () => {
  assert.throws(() => buildSnapshot("../x", "n", result("static_pit"), {}));
  assert.throws(() => buildSnapshot("ok", "n", { ...result("static_pit"), symbols: [] }, {}));
});

test("runScreener forwards AbortSignal to fetch", async () => {
  const originalFetch = globalThis.fetch;
  let capturedSignal: AbortSignal | null | undefined;
  const controller = new AbortController();
  globalThis.fetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
    capturedSignal = init?.signal;
    return new Response(JSON.stringify(result("static_pit")), {
      status: 200,
      headers: { "Content-Type": "application/json" },
    });
  }) as typeof fetch;
  try {
    const res = await runScreener({ mode: "pit", market: "kr", as_of: "2025-01-02" }, controller.signal);
    assert.equal(res.matched_count, 1);
    assert.equal(capturedSignal, controller.signal);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
