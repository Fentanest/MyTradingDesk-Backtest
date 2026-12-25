import assert from "node:assert/strict";
import test from "node:test";
import { opsRequestOptions } from "./ops-session";

test("opsRequestOptions adds CSRF headers and optional legacy bearer only", () => {
  assert.deepEqual(opsRequestOptions(), { headers: { "X-MTD-CSRF": "1" } });
  assert.deepEqual(opsRequestOptions("  legacy-token  "), {
    headers: { "X-MTD-CSRF": "1", Authorization: "Bearer legacy-token" },
  });
  assert.deepEqual(opsRequestOptions("   "), { headers: { "X-MTD-CSRF": "1" } });
});

test("opsRequestOptions forwards an optional AbortSignal", () => {
  const controller = new AbortController();
  const options = opsRequestOptions("token", controller.signal);
  assert.equal(options.signal, controller.signal);
  assert.deepEqual(options.headers, { "X-MTD-CSRF": "1", Authorization: "Bearer token" });
});
