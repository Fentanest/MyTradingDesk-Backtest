import assert from "node:assert/strict";
import test from "node:test";
import { runWithConcurrency } from "./async-pool";

test("runWithConcurrency 는 동시 상한과 입력 순서를 지킨다", async () => {
  let running = 0;
  let peak = 0;
  const out = await runWithConcurrency([1, 2, 3, 4, 5, 6, 7, 8, 9], 4, async (n) => {
    running += 1;
    peak = Math.max(peak, running);
    await new Promise((resolve) => setTimeout(resolve, 5 + (n % 3) * 3));
    running -= 1;
    return n * 10;
  });
  assert.equal(peak, 4);
  assert.deepEqual(out, [10, 20, 30, 40, 50, 60, 70, 80, 90]);
});

test("runWithConcurrency 는 취소되면 새 작업을 시작하지 않는다", async () => {
  let started = 0;
  let cancelled = false;
  await runWithConcurrency([1, 2, 3, 4, 5, 6], 2, async () => {
    started += 1;
    cancelled = true;
  }, () => cancelled);
  assert.equal(started, 1);
});

test("runWithConcurrency 는 빈 배열에서 빈 결과를 돌려준다", async () => {
  assert.deepEqual(await runWithConcurrency([], 4, async () => "never"), []);
});
