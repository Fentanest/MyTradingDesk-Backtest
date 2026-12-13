import assert from "node:assert/strict";
import test from "node:test";
import type { BuilderConditionGroup } from "@/generated/frontend-shared/strategy/builder-types";
import { strategyCheckErrorSummary } from "../../components/backtest/StrategyCheckDetails";
import { FUNDAMENTAL_PIT_BADGE, FUNDAMENTAL_PIT_NOTICE, groupUsesFundamental } from "./fundamental-pit";

const cond = (id: string, left: unknown, right: unknown) =>
  ({ id, left, operator: "less_than", right }) as unknown as BuilderConditionGroup["conditions"][number];

test("fund.* operands anywhere in the condition tree raise the PIT notice", () => {
  const price = { type: "price", priceField: "close" };
  const fund = { type: "fundamental", fundamentalField: "per" };
  const value = { type: "value", value: 15 };
  assert.equal(groupUsesFundamental({ logic: "AND", conditions: [cond("a", price, value)] }), false);
  assert.equal(groupUsesFundamental({ logic: "AND", conditions: [cond("a", fund, value)] }), true);
  assert.equal(groupUsesFundamental({ logic: "AND", conditions: [cond("a", price, fund)] }), true);
  assert.equal(
    groupUsesFundamental({ logic: "AND", conditions: [], groups: [{ logic: "OR", conditions: [cond("n", fund, value)] }] }),
    true,
  );
  assert.match(FUNDAMENTAL_PIT_BADGE, /워치봇 실전 전용\(백테스트 과거 재무 미지원\)/);
  assert.match(FUNDAMENTAL_PIT_NOTICE, /백테스트 실행은 거절/);
});

test("preflight codes for fundamentals and investor flow are shown as plain Korean guidance", () => {
  const summary = (code: string) => strategyCheckErrorSummary({ code, path: "strategy.entry", message: "" }, false);
  assert.match(summary("HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE"), /워치봇 실전 평가에서만 동작/);
  assert.match(summary("INVESTOR_FLOW_MARKET_UNSUPPORTED"), /국내\(KR\) 시장 전용/);
  assert.match(summary("INVESTOR_FLOW_UNAVAILABLE"), /수급 자료를 먼저 수집/);
  assert.match(summary("LEAN_INVESTOR_FLOW_UNSUPPORTED"), /캔들 재생/);
});
