/** N17: consume exact bytes emitted by the registered Go stale handler. Keep
 * rows/acquisition facts; expired base+optional authority cannot enter the cache.
 * A synthetic JSON mock with independently invented mapping was rejected. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { getOverseasLsChart, overseasChartExpiresAt } from "./overseas-market";

const wire = readFileSync(new URL("../../../../../api-gateway-go/handlers/testdata/n17-expired-overseas.json", import.meta.url), "utf8");
test("N17 actual Go expired response withdraws both authority layers and cache", async () => {
 const previous = globalThis.fetch;
 let calls = 0;
 globalThis.fetch = (async () => { calls++; return new Response(wire, { status:200, headers:{"content-type":"application/json"} }); }) as typeof fetch;
 try {
  const args = {symbol:"AAPL", exchange:"NAS", period:"1m", days:1, limit:5102};
  const first = await getOverseasLsChart(args);
  assert.equal(first.currentBarState,"missing_retryable");
  assert.equal(first.currentBarTs,null);
  assert.equal(first.currentBarFinality,null);
  assert.equal(first.currentBarCaptureCoverage,null);
  assert.equal(first.expectedBucket,"");
  assert.equal(first.persistenceCoverage.status,"unavailable");
  assert.equal(first.persistenceCoverage.reason,"invalid_metadata");
  assert.equal(first.persistenceCoverage.evaluated_range,null);
  assert.equal(first.persistenceCoverage.observed_at,null);
  assert.equal(first.providerFinality,"unknown");
  assert.equal(first.providerCapturedAt,null);
  assert.equal(first.intradayEvidence?.verdict.status,"unavailable");
  assert.equal(first.intradayEvidence?.verdict.reason,"cache_authority_expired");
  assert.equal(first.intradayEvidence?.verdict.window_complete,false);
  assert.equal(first.intradayEvidence?.verdict.wire_json,null);
  assert.equal(first.liveLegOutcome,"bars");
  assert.equal(first.liveLegRows,1);
  assert.equal(first.bars.length,2);
  assert.equal(first.bars[1].close,312.7);
  assert.equal(first.bars[1].volume,56235);
  assert.equal(first.stateAsOf,"2026-08-04T10:00:00-04:00");
  const now = Date.parse("2026-08-04T14:00:35Z");
  assert.ok(overseasChartExpiresAt(first,now,45_000)<=now);
  await getOverseasLsChart(args);
  assert.equal(calls,2);
 } finally { globalThis.fetch=previous; }
});
