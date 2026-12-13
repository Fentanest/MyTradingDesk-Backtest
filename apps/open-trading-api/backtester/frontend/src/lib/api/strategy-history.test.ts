import assert from "node:assert/strict";
import test from "node:test";
import { computeLineDiff, restoreStrategyVersion } from "./strategy-history";
import { ApiError } from "./client";

test("computeLineDiff marks added, deleted and unchanged lines", () => {
  assert.deepEqual(computeLineDiff("a\nb\nc", "a\nc\nd"), [
    { kind: "same", text: "a" }, { kind: "del", text: "b" }, { kind: "same", text: "c" }, { kind: "add", text: "d" },
  ]);
  assert.ok(computeLineDiff("x", "x").every(line => line.kind === "same"));
});

test("restore posts expected_sha256 and surfaces 409 as ApiError", async (t) => {
  const previous = globalThis.fetch;
  t.after(() => { globalThis.fetch = previous; });
  const hash = "a".repeat(64);
  let conflict = false;
  globalThis.fetch = (async (url, init) => {
    assert.match(String(url), /\/api\/strategies\/s1\/versions\/20260101T000000Z-0123456789ab\/restore$/);
    assert.equal(init?.method, "POST");
    assert.deepEqual(JSON.parse(String(init?.body)), { expected_sha256: hash });
    if (conflict) return new Response(JSON.stringify({ success: false, message: "conflict" }), { status: 409, headers: { "Content-Type": "application/json" } });
    return new Response(JSON.stringify({ success: true, data: { id: "s1", storage_id: "s1", name: "S", yaml: "y", source_sha256: hash, readonly: false, template: false } }), { headers: { "Content-Type": "application/json" } });
  }) as typeof fetch;
  assert.equal((await restoreStrategyVersion("s1", "20260101T000000Z-0123456789ab", hash)).source_sha256, hash);
  conflict = true;
  await assert.rejects(restoreStrategyVersion("s1", "20260101T000000Z-0123456789ab", hash), (e: unknown) => e instanceof ApiError && e.statusCode === 409);
});
