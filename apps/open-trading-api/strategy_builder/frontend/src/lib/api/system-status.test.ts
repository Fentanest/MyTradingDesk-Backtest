import assert from "node:assert/strict";
import test from "node:test";

import {
  formatOperatorError,
  issueOperatorChallenge,
  manualCredentialTarget,
  mutateCandleIngestion,
} from "./system-status";
import { ApiError } from "./client";

test("operator calls keep bearer in headers and bind exact E-CTL coordinates", async (t) => {
  const originalFetch = globalThis.fetch;
  const captured: Array<{ url: URL; headers: Headers; body: Record<string, unknown> }> = [];
  t.after(() => { globalThis.fetch = originalFetch; });
  globalThis.fetch = async (input, init) => {
    captured.push({
      url: new URL(String(input)),
      headers: new Headers(init?.headers),
      body: JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>,
    });
    return new Response(JSON.stringify({
      challenge_id: "challenge-1",
      expires_at: "2026-09-02T00:01:00Z",
      ttl_seconds: 60,
      request_id: "request-1",
      deduplicated: false,
    }), { status: 200, headers: { "content-type": "application/json" } });
  };

  const scope = { symbol: "005930" };
  await issueOperatorChallenge("memory-only-token", {
    operation_class: "ingestion_restart",
    scope,
    idempotency_key: "restart-test-001",
  });
  await mutateCandleIngestion(
    "memory-only-token", "restart", scope, "restart-test-001", "challenge-1", "checkpoint",
  );

  assert.deepEqual(captured.map((item) => item.url.pathname), [
    "/api/system/ops/challenges",
    "/api/system/ops/candle-ingestion/restart",
  ]);
  assert.ok(captured.every((item) => item.headers.get("authorization") === "Bearer memory-only-token"));
  assert.deepEqual(captured[0]?.body, {
    operation_class: "ingestion_restart",
    scope,
    idempotency_key: "restart-test-001",
  });
  assert.deepEqual(captured[1]?.body, {
    scope,
    idempotency_key: "restart-test-001",
    challenge_id: "challenge-1",
    restart_mode: "checkpoint",
  });
  assert.ok(captured.every((item) => !item.url.toString().includes("memory-only-token")));
});

test("manual validation maps only reviewed read-only targets and excludes Kiwoom", () => {
  assert.equal(manualCredentialTarget("kis:prod"), "kis");
  assert.equal(manualCredentialTarget("sec-client-identity"), "sec-client-identity");
  assert.equal(manualCredentialTarget("kiwoom:prod"), null);
  assert.equal(manualCredentialTarget("unknown"), null);
});

test("E-CTL error renderer exposes only the typed error coordinates", () => {
  const rendered = formatOperatorError(new ApiError(409, "raw response must stay hidden", {
    error: {
      code: "invalid_transition",
      category: "state_conflict",
      message: "paused 상태에서만 재개할 수 있습니다.",
      resumable: true,
      raw_body: "credential=must-not-render",
    },
  }));

  assert.equal(
    rendered,
    "[invalid_transition / state_conflict] paused 상태에서만 재개할 수 있습니다. · 재개 가능",
  );
  assert.ok(!rendered.includes("raw response"));
  assert.ok(!rendered.includes("credential"));
});
