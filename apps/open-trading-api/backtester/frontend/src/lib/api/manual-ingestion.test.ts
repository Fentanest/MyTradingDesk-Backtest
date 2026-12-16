import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import { MANUAL_BACKFILL_PERIODS, MANUAL_NO_AUTO_RETRY_NOTICE, UPDATE_SCHEDULED_RETRY_NOTICE, summarizeManualRun, triggerManualIngestion } from "./manual-ingestion";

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

test("BT #161 last_error 는 구조화된 분류만 번역하고 원문을 항상 함께 남긴다", () => {
  const cases: Array<[string, string]> = [
    ["load_target_symbols: failed to read collection targets: permission denied", "load_target_symbols: failed to read collection targets: permission denied"],
    ["load_target_symbols: collection targets unavailable", "load_target_symbols: collection targets unavailable"],
    ["reseed: reseed keys io error: invalid utf-8", "reseed: reseed keys io error: invalid utf-8"],
    ["load_target_symbols: read /data/new/symbols.json: No such file or directory (os error 2)", "load_target_symbols: read /data/new/symbols.json: No such file or directory (os error 2)"],
    ["runtime_write: GenerationBusy: parser occupied", "저장소 점유 (원문: runtime_write: GenerationBusy: parser occupied)"],
  ];
  for (const [raw, expected] of cases) {
    const s = summarizeManualRun({ running: false, last_error: raw });
    assert.equal(s.lastError, expected, raw);
  }
  assert.ok(!summarizeManualRun({ last_error: "runtime_write: GenerationBusy: parser occupied" }).lastError.includes("다음 시도를 기다립니다"));

  const s = summarizeManualRun({ running: false, last_error: "runtime_write: GenerationBusy: parser occupied" });
  assert.equal(s.retryManualRequired, true);
  assert.equal(s.retryNotice, MANUAL_NO_AUTO_RETRY_NOTICE);

  const basis = summarizeManualRun({ running: false, last_error: "krx:005930:D: basis_mismatch: scale mismatch" }, "kr");
  assert.equal(basis.lastError, "기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다. (원문: krx:005930:D: basis_mismatch: scale mismatch)");
  assert.equal(basis.needsReimport, true);
  assert.equal(basis.reimportHref, "/markets/candle-reimport?venue=krx&period=D&code=005930");

  const usBasis = summarizeManualRun({ last_error: "us:AAPL:W: kis_scale_mismatch: close differs" }, "us");
  assert.equal(usBasis.lastError, "한국투자 가격 기준 불일치 (원문: us:AAPL:W: kis_scale_mismatch: close differs)");
  assert.equal(usBasis.reimportHref, "/markets/candle-reimport?venue=us&period=W&code=AAPL");

  const credential = summarizeManualRun({ last_error: "credential_unavailable: no_ls_credentials" }, "us");
  assert.equal(credential.lastError, "수집에 사용할 증권사 인증 정보를 확인하지 못했습니다. (원문: credential_unavailable: no_ls_credentials)");
  assert.equal(credential.retryManualRequired, true);

  const collector = summarizeManualRun({ last_error: "collector: collectors_paused_or_maintenance" }, "kr", "update");
  assert.equal(collector.lastError, "수집 일시 정지 또는 점검 중입니다. (원문: collector: collectors_paused_or_maintenance)");
  assert.equal(collector.retryManualRequired, false);
  assert.equal(collector.retryNotice, UPDATE_SCHEDULED_RETRY_NOTICE);
  const collectorBackfill = summarizeManualRun({ last_error: "collector: core_engine_shutting_down" }, "us", "backfill");
  assert.equal(collectorBackfill.lastError, "서버가 종료 중입니다. (원문: collector: core_engine_shutting_down)");
  assert.equal(collectorBackfill.retryManualRequired, true);
  assert.equal(collectorBackfill.retryNotice, MANUAL_NO_AUTO_RETRY_NOTICE);
});

test("BT #161 자동 재시도 대기·횟수·다음 절대 시각을 요약하고 실패 없음은 비운다", () => {
  const retry = summarizeManualRun({
    running: false,
    last_error: "runtime_write: GenerationBusy: parser occupied",
    startup_retry_pending: true,
    startup_retry_attempts: 2,
    startup_retry_next_at: "2026-12-16T01:05:00Z",
  });
  assert.deepEqual([retry.retryPending, retry.retryAttempts, retry.retryNextAt, retry.retryManualRequired, retry.retryNotice], [true, 2, "2026-12-16 10:05:00 KST", false, ""]);

  const none = summarizeManualRun({ running: false, done: 1, total: 2, errors: 0 });
  assert.deepEqual(
    [none.lastError, none.retryPending, none.retryAttempts, none.retryNextAt, none.needsReimport, none.retryManualRequired, none.retryNotice],
    ["", false, 0, "", false, false, ""],
  );
});
