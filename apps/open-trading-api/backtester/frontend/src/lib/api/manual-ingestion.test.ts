import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import { MANUAL_BACKFILL_PERIODS, summarizeManualRun, triggerManualIngestion } from "./manual-ingestion";

const realFetch = globalThis.fetch;
afterEach(() => { globalThis.fetch = realFetch; });

test("summarizeManualRun 은 진행률·오류·현재 키를 요약하고 빈 입력을 견딘다", () => {
  const s = summarizeManualRun({ running: true, done: 25, total: 100, errors: 2, current_key: "AAPL:D", updated_at: "t", stopped_because: "x", deepen: { state: "probing" } });
  assert.deepEqual([s.running, s.progressPct, s.errors, s.currentKey, s.deepen], [true, 25, 2, "AAPL:D", "probing"]);
  const empty = summarizeManualRun(null);
  assert.equal(empty.running, false);
  assert.equal(empty.progressPct, null);
});

test("실제 Rust 미장 증분 응답은 legs_total 로 진행률을 낸다", () => {
  const s = summarizeManualRun({ running: true, legs_total: 200, done: 50, errors: 0, current: "AAPL", updated_at: "t", stopped_because: null });
  assert.deepEqual([s.total, s.progressPct, s.currentKey, s.stoppedBecause], [200, 25, "AAPL", ""]);
});

test("실제 Rust 미장 백필 응답의 평탄 deepen_* 필드를 요약한다", () => {
  const s = summarizeManualRun({ running: true, mode: "deepen", total: 10, done: 1, deepen_note: "edate 확인 중", deepen_bottomed: [{ s: "A" }, { s: "B" }], deepen_partial_day: [{ s: "C" }], deepen_past_edate_supported: null });
  assert.equal(s.deepen, "딥닝 · edate 확인 중 · 바닥 2건 · 부분절단 1건");
  assert.equal(summarizeManualRun({ mode: "backfill", deepen_bottomed: [], deepen_partial_day: [] }).deepen, "");
});

test("주기 목록은 국장 5종, 미장 13종", () => {
  assert.equal(MANUAL_BACKFILL_PERIODS.kr.length, 5);
  assert.equal(MANUAL_BACKFILL_PERIODS.us.length, 13);
});

test("triggerManualIngestion 은 챌린지(operation_class·scope)를 먼저 받고 올바른 경로로 POST 한다", async () => {
  const calls: Array<{ url: string; body: Record<string, unknown> }> = [];
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    const body = JSON.parse(String(init?.body ?? "{}"));
    calls.push({ url: String(url), body });
    const payload = String(url).endsWith("/challenges") ? { challenge_id: "c1", expires_at: "", ttl_seconds: 60 } : { status: "success" };
    return new Response(JSON.stringify(payload), { status: 200, headers: { "content-type": "application/json" } });
  }) as typeof fetch;
  await triggerManualIngestion("us", "deepen", "tok");
  await triggerManualIngestion("kr", "backfill", "tok", { periods: ["D"] });
  assert.equal(calls.length, 4);
  assert.equal(calls[0].body.operation_class, "ingestion_manual_deepen");
  assert.deepEqual(calls[0].body.scope, { asset: "equity_us" });
  assert.ok(calls[1].url.endsWith("/api/system/ops/candle-ingestion/markets/us/deepen"));
  assert.equal(calls[1].body.challenge_id, "c1");
  assert.equal(calls[1].body.idempotency_key, calls[0].body.idempotency_key);
  assert.equal(calls[2].body.operation_class, "ingestion_manual_backfill");
  assert.ok(calls[3].url.endsWith("/markets/kr/backfill/start"));
  assert.deepEqual(calls[3].body.periods, ["D"]);
});
