import assert from "node:assert/strict";
import test from "node:test";
import { dateEpoch, domesticMinuteEpoch } from "./index-series";
import {
  fetchCachedIndexSeries,
  fetchDomesticDailySeries,
  fetchDomesticTile,
  MAJOR_INDICES,
} from "./indices-data";

const row = (date: string, close: string) => ({
  stck_bsop_date: date,
  bsop_hour: "093000",
  bstp_nmix_prpr: close,
  bstp_nmix_oprc: close,
  bstp_nmix_hgpr: close,
  bstp_nmix_lwpr: close,
  acml_vol: "10",
});

async function withFetch<T>(reply: (url: string) => unknown, run: () => Promise<T>): Promise<T> {
  const original = globalThis.fetch;
  globalThis.fetch = (async input => new Response(JSON.stringify(reply(String(input))), {
    status: 200,
    headers: { "content-type": "application/json" },
  })) as typeof fetch;
  try { return await run(); } finally { globalThis.fetch = original; }
}

test("N13 U9 Sep 3 stored daily and Sep 7 server row retain their own dates", async () => {
  await withFetch(() => ({ status: "success", data: { output2: [row("20260907", "107"), row("20260903", "103")] } }), async () => {
    const points = await fetchDomesticDailySeries("0001");
    assert.deepEqual(points.map(point => point.date), ["20260903", "20260907"]);
    assert.deepEqual(points.map(point => point.timestamp), [dateEpoch("20260903"), dateEpoch("20260907")]);
    assert.deepEqual(points.map(point => point.close), [103, 107]);
  });
  await withFetch(() => ({ status: "success", data: {
    chart_data_as_of: "20260907",
    live_quote: { bstp_nmix_prpr: "107" },
    output2: [row("20260903", "103"), row("20260907", "107")],
  } }), async () => {
    const tile = await fetchDomesticTile(MAJOR_INDICES[0]);
    assert.equal(tile.chartDataAsOf, "20260907");
    assert.deepEqual(tile.points.map(point => point.timestamp), [domesticMinuteEpoch("20260907", "093000")]);
  });
});

test("N13 U9 absent current authority keeps Sep 3 without attaching browser Sep 7", async () => {
  const originalNow = Date.now;
  Date.now = () => Date.parse("2026-09-07T06:00:00Z");
  try {
    await withFetch(() => ({ status: "success", data: {
      chart_data_as_of: "20260903",
      live_quote: { bstp_nmix_prpr: "999" },
      output2: [row("20260903", "103")],
    } }), async () => {
      const tile = await fetchDomesticTile(MAJOR_INDICES[0]);
      assert.equal(tile.price, 999);
      assert.equal(tile.chartDataAsOf, "20260903");
      assert.equal(tile.dataAsOf, undefined);
      assert.deepEqual(tile.points.map(point => point.timestamp), [domesticMinuteEpoch("20260903", "093000")]);
    });
  } finally { Date.now = originalNow; }
});

test("N13 U9 cache keys separate mode and timeframe; force replaces failed promise", async () => {
  const def = { ...MAJOR_INDICES[3], code: "N13U9CACHEMODES" };
  let calls = 0;
  let fail = true;
  await withFetch(url => {
    calls++;
    assert.match(url, /N13U9CACHEMODES/);
    return fail ? { unavailable: true } : {
      candles: [{ ts: dateEpoch("20260903"), open: 1, high: 1, low: 1, close: 1, volume: 0 }],
    };
  }, async () => {
    const first = fetchCachedIndexSeries(def, "D", "prod");
    await assert.rejects(first);
    assert.equal(fetchCachedIndexSeries(def, "D"), first);
    await assert.rejects(first);
    assert.equal(calls, 1);
    fail = false;
    const alternate = fetchCachedIndexSeries(def, "D", "paper");
    assert.notEqual(alternate, first);
    await alternate;
    assert.equal(calls, 2);
    const forced = fetchCachedIndexSeries(def, "D", "prod", { force: true });
    assert.notEqual(forced, first);
    await forced;
    assert.equal(fetchCachedIndexSeries(def, "D"), forced);
    assert.equal(calls, 3);
    await fetchCachedIndexSeries(def, "W", "prod");
    assert.equal(calls, 4);
  });
});
