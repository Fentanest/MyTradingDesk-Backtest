import assert from "node:assert/strict";
import test from "node:test";
import { apiGet, apiPost } from "./client";

test("공용 GET·POST는 메모리 operator bearer를 헤더로만 전달한다", async (t) => {
  const previous = globalThis.fetch;
  const requests: Array<{ url: string; headers: Headers }> = [];
  globalThis.fetch = (async (input, init) => {
    requests.push({ url: String(input), headers: new Headers(init?.headers) });
    return new Response(JSON.stringify({ status: "success" }), {
      status: 200, headers: { "Content-Type": "application/json" },
    });
  }) as typeof fetch;
  t.after(() => { globalThis.fetch = previous; });
  const token = "memory-only-token";
  const options = { headers: { Authorization: `Bearer ${token}` } };
  await apiGet("/api/synthetic/operator-read", options);
  await apiPost("/api/synthetic/operator-write", {}, options);
  assert.equal(requests.length, 2);
  assert.ok(requests.every(({ headers }) => headers.get("authorization") === `Bearer ${token}`));
  assert.ok(requests.every(({ url }) => !url.includes(token)));
});
