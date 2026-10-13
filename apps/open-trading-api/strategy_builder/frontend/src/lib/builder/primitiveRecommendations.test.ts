import assert from "node:assert/strict";
import test from "node:test";

import { analyzePrimitiveStructure } from "./primitiveRecommendations";
import type { BuilderAlgorithmGraph, BuilderConditionGroup } from "@/types/builder";

const empty: BuilderConditionGroup = { logic: "AND", conditions: [] };

test("primitive recommendations read condition operators, operands, and graph edges", () => {
  const entry: BuilderConditionGroup = {
    logic: "AND",
    conditions: [{
      id: "enter",
      left: { type: "price", priceField: "close" },
      operator: "greater_than",
      right: { type: "value", value: 100 },
    }],
  };
  const graph: BuilderAlgorithmGraph = {
    entryTrigger: "bar_close",
    entrypoints: [{ id: "bar", trigger: "bar_close" }],
    nodes: [
      { id: "indicator_rsi", kind: "indicator", title: "RSI", position: { x: 0, y: 0 } },
      { id: "entry_condition", kind: "condition", title: "close > 100", data: { stage: "entry" }, position: { x: 1, y: 1 } },
    ],
    edges: [],
  };
  const analysis = analyzePrimitiveStructure({
    goal: "돌파 뒤 차이 비율을 계산",
    entry,
    exit: empty,
    graph,
  });

  assert.deepEqual(analysis.inventory.operators, ["greater_than"]);
  assert.deepEqual(analysis.inventory.operandTypes, ["price", "value"]);
  const ids = analysis.recommendations.map((row) => row.id);
  assert.ok(ids.includes("inverse-exit"));
  assert.ok(ids.includes("temporal-cross"));
  assert.ok(ids.includes("arithmetic-expression"));
  assert.ok(ids.includes("connect-unused-indicators"));
  assert.ok(ids.includes("connect-control-path"));
});

test("event trigger and trading stage require their matching operand and loop", () => {
  const trading: BuilderConditionGroup = {
    logic: "AND",
    conditions: [{
      id: "manage",
      left: { type: "price", priceField: "close" },
      operator: "less_than",
      right: { type: "value", value: 90 },
    }],
  };
  const analysis = analyzePrimitiveStructure({
    goal: "체결 후 관리",
    entry: empty,
    trading,
    exit: empty,
    graph: {
      entryTrigger: "order_fill",
      entrypoints: [{ id: "fill", trigger: "order_fill" }],
      nodes: [],
      edges: [],
    },
  });
  const ids = analysis.recommendations.map((row) => row.id);
  assert.ok(ids.includes("event-operand"));
  assert.ok(ids.includes("trading-loop"));
});

test("expression arithmetic and complete opposite exit are recognized", () => {
  const entry: BuilderConditionGroup = {
    logic: "AND",
    conditions: [{
      id: "enter",
      left: { type: "indicator", indicatorAlias: "fast" },
      operator: "cross_above",
      right: { type: "indicator", indicatorAlias: "slow" },
    }],
  };
  const exit: BuilderConditionGroup = {
    logic: "AND",
    conditions: [{
      id: "exit",
      left: { type: "indicator", indicatorAlias: "fast" },
      operator: "cross_below",
      right: { type: "indicator", indicatorAlias: "slow" },
    }],
  };
  const analysis = analyzePrimitiveStructure({
    goal: "두 지표 비율 전략",
    entry,
    exit,
    graph: {
      entryTrigger: "bar_close",
      entrypoints: [{ id: "bar", trigger: "bar_close" }],
      nodes: [{
        id: "expression",
        kind: "condition",
        title: "ratio",
        data: { mode: "expression", expression: "fast / slow > 1.05" },
        position: { x: 0, y: 0 },
      }],
      edges: [{ id: "edge", source: "expression", target: "action", branch: "true" }],
    },
  });
  assert.equal(analysis.inventory.hasArithmeticExpression, true);
  assert.ok(!analysis.recommendations.some((row) => row.id === "inverse-exit-direction"));
  assert.ok(!analysis.recommendations.some((row) => row.id === "arithmetic-expression"));
});
