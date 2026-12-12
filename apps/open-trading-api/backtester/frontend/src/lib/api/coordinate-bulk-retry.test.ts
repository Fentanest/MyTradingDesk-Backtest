import assert from "node:assert/strict";
import test from "node:test";

import { findMatchingExpectedRow, MAX_BULK_RETRY, retryHeldCoordinate, runBulkHeldRetry, type HeldRetryTarget, type RetryDeps } from "./coordinate-bulk-retry";
import type { ExpectedCoordinatePage } from "./n7s9-lrh";

const rev = `rev1:${"b".repeat(64)}`;
const coord = (n: number) => `coord1:${String(n).padStart(64, "0")}`;
const target = (n: number, extra: Partial<HeldRetryTarget> = {}): HeldRetryTarget => ({ row_id: `r${n}`, owner: "kr_incremental", symbol: `S${n}`, venue: "krx", timeframe: "D", bucket_id: "2026-10-30", ...extra });
const expectedRow = (n: number, over: { eligible?: boolean; security_key?: string } = {}) => ({
  row_id: `row1:${n}`, coordinate_id: coord(n), owner: "kr_incremental", snapshot_campaign_id: "c1",
  identity: { symbol: `S${n}`, venue: "krx", timeframe: "D", bucket_id: "2026-10-30", ...(over.security_key ? { security_key: over.security_key } : {}) },
  retry: { supported: true, eligible: over.eligible ?? true, reason: over.eligible === false ? "not_before" : null, native_owner: "x", coordinate_revision: rev, not_before: null },
});
const pageOf = (rows: unknown[]) => ({ snapshot_id: "snap1", rows }) as unknown as ExpectedCoordinatePage;

function fakeDeps(rowsFor: (t: string) => unknown[], calls: string[] = []): Partial<RetryDeps> {
  let k = 0;
  return {
    getExpected: async (_o, filters) => { calls.push(`get:${filters?.symbol}`); return pageOf(rowsFor(filters?.symbol ?? "")); },
    challenge: async (_t, binding) => { calls.push(`challenge:${binding.idempotency_key}`); return { challenge_id: `ch-${binding.idempotency_key}` } as never; },
    retry: async (_t, body) => { calls.push(`post:${body.idempotency_key}:${body.challenge_id}:${body.snapshot_id}`); return { state: "queued" } as never; },
    newKey: () => `k${++k}`,
  };
}

test("findMatchingExpectedRow distinguishes security_key", () => {
  const page = pageOf([expectedRow(1, { security_key: "A" }), expectedRow(1, { security_key: "B" })]);
  assert.equal(findMatchingExpectedRow(page, target(1, { security_key: "B" }))?.identity["security_key" as never], "B");
  assert.equal(findMatchingExpectedRow(page, target(2)), undefined);
});

test("retryHeldCoordinate runs challenge then POST with the fresh snapshot and revision", async () => {
  const calls: string[] = [];
  const out = await retryHeldCoordinate("tok", target(1), fakeDeps(() => [expectedRow(1)], calls));
  assert.equal(out.status, "queued");
  assert.deepEqual(calls, ["get:S1", "challenge:k1", "post:k1:ch-k1:snap1"]);
});

test("retryHeldCoordinate skips when not eligible or not found, without challenge", async () => {
  const calls: string[] = [];
  assert.equal((await retryHeldCoordinate("tok", target(1), fakeDeps(() => [expectedRow(1, { eligible: false })], calls))).status, "skipped");
  assert.equal((await retryHeldCoordinate("tok", target(1), fakeDeps(() => [], calls))).status, "skipped");
  assert.deepEqual(calls, ["get:S1", "get:S1"]);
});

test("retryHeldCoordinate reports failure instead of throwing", async () => {
  const out = await retryHeldCoordinate("tok", target(1), { getExpected: async () => { throw new Error("boom"); } });
  assert.equal(out.status, "failed");
});

test("runBulkHeldRetry caps at MAX_BULK_RETRY and uses an independent key per coordinate", async () => {
  const calls: string[] = [];
  const targets = [...Array(MAX_BULK_RETRY + 5)].map((_, i) => target(i));
  const out = await runBulkHeldRetry("tok", targets, () => {}, () => false, fakeDeps(t => [expectedRow(Number(t.slice(1)))], calls));
  assert.equal(out.length, MAX_BULK_RETRY);
  assert.equal(new Set(calls.filter(c => c.startsWith("challenge:"))).size, MAX_BULK_RETRY);
});

test("runBulkHeldRetry marks the rest cancelled once cancelled", async () => {
  let done = 0;
  const out = await runBulkHeldRetry("tok", [target(1), target(2), target(3)], () => { done++; }, () => done >= 1, fakeDeps(t => [expectedRow(Number(t.slice(1)))]));
  assert.deepEqual(out.map(o => o.status), ["queued", "cancelled", "cancelled"]);
});
