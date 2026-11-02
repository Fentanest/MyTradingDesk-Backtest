import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import test from "node:test";
import { ApiError } from "./client";
import { badRowBinding, badRowQuery, changeBadRows, getBadRows, goJsonString, normalizeBatch } from "./provider-bad-rows";

const h = (c: string) => c.repeat(64);

test("challenge scope matches Go json digest: sorted, deduped, escaped, 21 rejected", async () => {
  assert.equal(goJsonString("a<b>& é"), "\"a\\u003cb\\u003e\\u0026\\u2028é\"");
  const items = [{ id: h("b"), revision: 2, raw_row_sha256: h("1") }, { id: h("a"), revision: 1, raw_row_sha256: h("2") }, { id: h("a"), revision: 1, raw_row_sha256: h("2") }];
  const { binding } = await badRowBinding("approve", items, "  <제외>  ", "k");
  const canonical = `{"action":"approve","items":[{"id":"${h("a")}","revision":1,"raw_row_sha256":"${h("2")}"},{"id":"${h("b")}","revision":2,"raw_row_sha256":"${h("1")}"}],"reason":"\\u003c제외\\u003e"}`;
  assert.equal(binding.scope.request_id, `badrow1:${createHash("sha256").update(canonical).digest("hex")}`);
  assert.equal(binding.operation_class, "provider_bad_row_approve");
  assert.throws(() => normalizeBatch(Array.from({ length: 21 }, (_, i) => ({ id: i.toString(16).padStart(64, "0"), revision: 1, raw_row_sha256: h("1") })), "x"));
  assert.throws(() => normalizeBatch([items[0], { ...items[0], revision: 3 }], "x"));
});

test("filters in query; old schema is an error not an empty list; 409/429/501 keep status", async () => {
  assert.equal(badRowQuery({ market: "us", status: "detected_unhandled", page: 1, symbol: "" }), "market=us&status=detected_unhandled");
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async () => Response.json({ schema_version: 1, items: [], total: 0 });
    await assert.rejects(getBadRows({ market: "kr" }));
    for (const status of [409, 429, 501]) {
      globalThis.fetch = async path => String(path).endsWith("challenges") ? Response.json({ challenge_id: "c" }) : Response.json({ error: { code: "x" } }, { status });
      await assert.rejects(changeBadRows("refetch", "t", [{ id: h("a"), revision: 1, raw_row_sha256: h("1") }], "r", "k"), (e: unknown) => e instanceof ApiError && e.statusCode === status);
    }
  } finally { globalThis.fetch = original; }
});
