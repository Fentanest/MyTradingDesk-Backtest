/** N4 pricing client keeps decimal payloads exact and never refreshes Overview. */

import assert from "node:assert/strict";
import test from "node:test";

import {
  getPortfolioProjection,
  getPricingSettings,
  patchPricingRow,
  restoreAllPricing,
  restorePricingRow,
} from "./pricing";

test("pricing reads are tokenless and mutations carry bearer plus exact sparse patch", async (t) => {
  const originalFetch = globalThis.fetch;
  const calls: Array<{ method: string; url: URL; headers: Headers; body: Record<string, unknown> }> = [];
  t.after(() => { globalThis.fetch = originalFetch; });
  globalThis.fetch = async (input, init) => {
    const url = new URL(String(input));
    calls.push({
      method: init?.method ?? "GET",
      url,
      headers: new Headers(init?.headers),
      body: JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>,
    });
    const data = url.pathname.endsWith("/projection")
      ? { calculated_at: "2026-09-05T00:00:00Z", projection_as_of: "2026-09-05T00:00:00Z", pricing_revision: "b", projections: [] }
      : url.pathname.endsWith("/pricing/settings")
        ? { schema_version: 1, accounts: [], runtime_policy: { broker_projection_ttl_seconds: 30, quote_stale_seconds: 10, quote_future_skew_seconds: 5, projection_throttle_ms: 1000 }, pricing_revision: "a", writes_locked: false, warnings: [], rows: [] }
        : { account_ref: "acct_abcdefghijklmnopqrstuvwx", overrides: [], pricing_revision: "c", request_id: "op-1", deduplicated: false };
    return new Response(JSON.stringify({ status: "success", data }), { status: 200, headers: { "content-type": "application/json" } });
  };

  const accountRef = "acct_abcdefghijklmnopqrstuvwx";
  const auth = { idempotency_key: "pricing-test-001", challenge_id: "challenge-1" };
  await getPricingSettings(accountRef);
  await getPortfolioProjection({
    account_ref: accountRef,
    venue_axis: "UN",
    prices: [{ market: "kr", symbol: "005930", price: "81234.567", quoted_at: "2026-09-05T00:00:00Z" }],
  });
  await patchPricingRow("memory-token", accountRef, "kiwoom.kr.stock.krx", { "/notional_rate": "0.00015123456789" }, auth);
  await restorePricingRow("memory-token", accountRef, "kiwoom.kr.stock.krx", auth);
  await restoreAllPricing("memory-token", accountRef, auth);

  assert.deepEqual(calls.map((call) => [call.method, call.url.pathname]), [
    ["GET", "/api/portfolio/pricing/settings"],
    ["POST", "/api/portfolio/projection"],
    ["PATCH", `/api/portfolio/pricing/settings/${accountRef}/rows/kiwoom.kr.stock.krx`],
    ["DELETE", `/api/portfolio/pricing/settings/${accountRef}/rows/kiwoom.kr.stock.krx`],
    ["DELETE", `/api/portfolio/pricing/settings/${accountRef}/overrides`],
  ]);
  assert.equal(calls[0]?.headers.get("authorization"), null);
  assert.equal(calls[1]?.headers.get("authorization"), null);
  assert.ok(calls.slice(2).every((call) => call.headers.get("authorization") === "Bearer memory-token"));
  assert.deepEqual(calls[2]?.body, { ...auth, patch: { "/notional_rate": "0.00015123456789" } });
  assert.equal((calls[1]?.body.prices as Array<{ price: string }>)[0]?.price, "81234.567");
  assert.ok(calls.every((call) => !call.url.pathname.endsWith("/overview")));
  assert.ok(calls.every((call) => !call.url.toString().includes("memory-token")));
});

test("N4 ETF BLOCK response preserves reason, null, empty components and policy revision", async (t) => {
  const originalFetch = globalThis.fetch;
  t.after(() => { globalThis.fetch = originalFetch; });
  const block = {
    market: "kr", symbol: "069500", projection_price: "11000", currency: "KRW",
    status: "unavailable", reason: "etf_tax_evidence_unavailable",
    projected_after_cost_return_pct: null, conservative_venue_assumption: false, components: [],
  };
  globalThis.fetch = async (_input, init) => {
    assert.equal(JSON.parse(String(init?.body)).pricing_revision_seen, "old-policy");
    return new Response(JSON.stringify({ status: "success", data: {
      calculated_at: "2026-09-09T01:00:00Z", projection_as_of: "2026-09-09T01:00:00Z",
      pricing_revision: "new-tax-policy", projections: [block],
    } }), { status: 200, headers: { "content-type": "application/json" } });
  };
  const response = await getPortfolioProjection({ account_ref: "acct_abcdefghijklmnopqrstuvwx", venue_axis: "UN", prices: [], pricing_revision_seen: "old-policy" });
  assert.equal(response.pricing_revision, "new-tax-policy");
  assert.deepEqual(Object.fromEntries(Object.keys(block).map(key => [key, response.projections[0][key as keyof typeof response.projections[0]]])), block);
  assert.equal(response.projections[0].native?.purchase_amount.amount, null);
  assert.equal(response.projections[0].projected_after_cost_return_pct, null);
  assert.deepEqual(response.projections[0].components, []);
});
