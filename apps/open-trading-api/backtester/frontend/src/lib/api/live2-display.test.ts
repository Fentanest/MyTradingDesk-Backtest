import assert from "node:assert/strict";
import test from "node:test";
import { statusTimestamp } from "../display";
import { listStrategies } from "./strategies";

test("LIVE2 운영 시각은 KST로 표시하고 시각 미확인은 원문을 노출하지 않는다", () => {
  assert.equal(statusTimestamp("2026-10-25T18:14:31.716Z"), "2026-10-26 03:14:31 KST");
  assert.equal(statusTimestamp("2026-10-26T03:14:31+09:00"), "2026-10-26 03:14:31 KST");
  for (const value of [null, "invalid", "2026-10-26T03:14:31"]) assert.equal(statusTimestamp(value), "미확인");
});

test("LIVE2 전략 목록의 고정 금액·수량 이름을 번역하고 실행 ID를 보존한다", async t => {
  t.mock.method(globalThis, "fetch", async () => new Response(JSON.stringify({ strategies: [
    { id: "fixed_cash", name: "fixed_cash 진입", description: "fixed_qty 기준" },
    { id: "custom", name: "사용자 전략", description: "내 설명" },
  ] }), { status: 200, headers: { "Content-Type": "application/json" } }));
  const result = await listStrategies();
  assert.equal(result.data[0].id, "fixed_cash");
  assert.equal(result.data[0].name, "고정 금액 진입");
  assert.equal(result.data[0].description, "고정 수량 기준");
  assert.equal(result.data[1].name, "사용자 전략");
});
