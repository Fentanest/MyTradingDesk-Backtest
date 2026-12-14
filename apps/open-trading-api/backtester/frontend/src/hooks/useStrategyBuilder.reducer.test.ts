import assert from "node:assert/strict";
import test from "node:test";

import { builderReducer } from "./useStrategyBuilder";
import { createInitialAlgorithmState } from "@/generated/frontend-shared/strategy/algorithmGraph";
import { DEFAULT_RISK_MANAGEMENT, type BuilderState } from "@/generated/frontend-shared/strategy/builder-types";

function baseState(): BuilderState {
  const base = {
    metadata: { id: "t", name: "t", description: "", category: "c", tags: [], author: "a" },
    indicators: [],
    entry: { logic: "AND" as const, conditions: [] },
    exit: { logic: "OR" as const, conditions: [] },
    risk: JSON.parse(JSON.stringify(DEFAULT_RISK_MANAGEMENT)),
  };
  return { ...base, algorithm: createInitialAlgorithmState(base) } as BuilderState;
}

test("SET_MAX_POSITION_SIZE 는 값을 넣고 undefined 로 지운다", () => {
  const on = builderReducer(baseState(), { type: "SET_MAX_POSITION_SIZE", payload: 0.3 });
  assert.equal(on.maxPositionSize, 0.3);
  assert.equal(builderReducer(on, { type: "SET_MAX_POSITION_SIZE", payload: undefined }).maxPositionSize, undefined);
});

test("SET_WATCH_BOT 은 신호 봉을 검증 문맥(signalTimeframe)과 함께 갱신·제거한다", () => {
  const on = builderReducer(baseState(), { type: "SET_WATCH_BOT", payload: { signal_timeframe: "15m" } });
  assert.equal(on.signalTimeframe, "15m");
  const off = builderReducer(on, { type: "SET_WATCH_BOT", payload: undefined });
  assert.equal(off.watchBot, undefined);
  assert.equal(off.signalTimeframe, undefined);
});

test("SET_STRATEGY_ORDER 는 주문을 넣고, 시장가(undefined)는 키 자체를 지운다", async () => {
  const { buildYamlString } = await import("@/generated/frontend-shared/strategy/yamlSerializer");
  const on = builderReducer(baseState(), { type: "SET_STRATEGY_ORDER", payload: { type: "limit", offset_pct: -1, time_in_force: "DAY" } });
  assert.deepEqual(on.strategyOrder, { type: "limit", offset_pct: -1, time_in_force: "DAY" });
  assert.match(buildYamlString(on), /order:\n\s+type: limit/);
  const off = builderReducer(on, { type: "SET_STRATEGY_ORDER", payload: undefined });
  assert.equal("strategyOrder" in off, false);
  assert.doesNotMatch(buildYamlString(off), /order:/);
});
