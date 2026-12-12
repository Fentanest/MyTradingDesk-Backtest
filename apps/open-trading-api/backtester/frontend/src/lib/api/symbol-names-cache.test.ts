import assert from "node:assert/strict";
import { test } from "node:test";
import { createSymbolNameStores, fetchSymbolNameOnce, mapWithConcurrency, SYMBOL_FAILURE_COOLDOWN_MS } from "./symbol-names-cache";

test("정상 응답은 캐시하고 이름 없음은 빈 문자열로 둔다", async () => {
  const s = createSymbolNameStores();
  assert.equal(await fetchSymbolNameOnce("kr:005930", async () => "삼성전자", s, 0), true);
  assert.equal(s.cache.get("kr:005930"), "삼성전자");
  await fetchSymbolNameOnce("kr:999999", async () => undefined, s, 0);
  assert.equal(s.cache.get("kr:999999"), "");
  assert.equal(s.inflight.size, 0);
});

test("일시 오류는 캐시하지 않고 쿨다운 뒤 복구된다", async () => {
  const s = createSymbolNameStores();
  let calls = 0;
  const flaky = async () => { calls++; if (calls === 1) throw new Error("503"); return "삼성전자"; };
  assert.equal(await fetchSymbolNameOnce("kr:005930", flaky, s, 1000), false);
  assert.equal(s.cache.has("kr:005930"), false);
  assert.equal(s.inflight.has("kr:005930"), false);
  await fetchSymbolNameOnce("kr:005930", flaky, s, 1000 + SYMBOL_FAILURE_COOLDOWN_MS - 1);
  assert.equal(calls, 1);
  await fetchSymbolNameOnce("kr:005930", flaky, s, 1000 + SYMBOL_FAILURE_COOLDOWN_MS);
  assert.equal(calls, 2);
  assert.equal(s.cache.get("kr:005930"), "삼성전자");
});

test("진행 중인 같은 키는 한 번만 조회한다", async () => {
  const s = createSymbolNameStores();
  let calls = 0;
  const slow = async () => { calls++; await new Promise(r => setTimeout(r, 10)); return "A"; };
  await Promise.all([fetchSymbolNameOnce("us:A", slow, s, 0), fetchSymbolNameOnce("us:A", slow, s, 0)]);
  assert.equal(calls, 1);
});

test("mapWithConcurrency 는 동시 상한과 입력 순서를 지킨다", async () => {
  let running = 0, peak = 0;
  const out = await mapWithConcurrency([1, 2, 3, 4, 5, 6, 7, 8, 9], 4, async n => {
    running++; peak = Math.max(peak, running);
    await new Promise(r => setTimeout(r, 5 + (n % 3) * 3));
    running--; return n * 10;
  });
  assert.equal(peak, 4);
  assert.deepEqual(out, [10, 20, 30, 40, 50, 60, 70, 80, 90]);
});

test("mapWithConcurrency 는 취소되면 새 작업을 시작하지 않는다", async () => {
  let started = 0, cancelled = false;
  await mapWithConcurrency([1, 2, 3, 4, 5, 6], 2, async () => { started++; cancelled = true; }, () => cancelled);
  assert.equal(started, 1);
});
