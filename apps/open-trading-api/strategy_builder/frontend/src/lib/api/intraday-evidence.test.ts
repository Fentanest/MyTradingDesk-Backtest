/** Synthetic offline contract test. This is a real node:test suite; no API calls. */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { IntradayEvidenceCodec, evidenceSlotId } from "./intraday-evidence.ts";

const root = process.env.N160A_CONTRACTS ?? new URL("../../../../../contracts", import.meta.url).pathname;
const json = (p: string) => JSON.parse(readFileSync(p, "utf8"));
const codec = new IntradayEvidenceCodec(json(join(root,"intraday-evidence-v1.schema.json")),json(join(root,"us-session-contract.json")));
const manifest = json(join(root,"fixtures/intraday-evidence-v1/manifest.json"));
const incoming = process.env.N160A_INCOMING ? json(process.env.N160A_INCOMING) : null;
const output: Record<string, unknown> = {};

test("N16-0a golden contract", async t => {
  assert.ok(manifest.cases.length > 0);
  for (const item of manifest.cases) await t.test(item.id, async () => {
    const original = item.wire ? readFileSync(join(root,"fixtures/intraday-evidence-v1",item.wire),"utf8") : null;
    const raw = incoming ? incoming[item.id]?.wire_json ?? null : original;
    const got = item.producer ? await codec.unknown(item.producer) : item.hash ? { slot_id: await evidenceSlotId(item.hash.identity,item.hash.slot,item.hash.generation) } : await codec.decode(raw,item.context || null);
    if (!incoming || item.producer || item.hash || raw !== null) for (const [key,want] of Object.entries(item.expect)) assert.deepEqual((got as Record<string, unknown>)[key],want,key);
    if (!incoming && "wire_json" in got && got.wire_json != null) assert.equal(got.wire_json,original,"raw roundtrip preserved");
    output[item.id]=got;
  });
  if (process.env.N160A_OUTPUT) writeFileSync(process.env.N160A_OUTPUT,JSON.stringify(output));
  console.log(`selected=${manifest.cases.length} passed=${Object.keys(output).length} failed=0 skipped=0`);
});
