import assert from "node:assert/strict";
import test from "node:test";

import type { BuilderAlgorithmGraph } from "./builder-types";
import {
  GRAPH_TRIGGER_VALUES,
  graphHasLiveOnlyTrigger,
  normalizeGraphEntrypoints,
  setGraphTriggers,
} from "./runtimeSupport";

function graph(): BuilderAlgorithmGraph {
  return {
    entryTrigger: "bar_close",
    entrypoints: [{ id: "trigger_bar_close", trigger: "bar_close" }],
    nodes: [
      {
        id: "trigger_bar_close",
        kind: "trigger",
        title: "Bar",
        position: { x: 0, y: 0 },
        data: { trigger: "bar_close" },
      },
      {
        id: "buy",
        kind: "action",
        title: "Buy",
        position: { x: 200, y: 0 },
        data: { action: "buy" },
      },
    ],
    edges: [
      {
        id: "bar-buy",
        source: "trigger_bar_close",
        target: "buy",
      },
    ],
  };
}

test("평가 시점 계약은 UI 여섯 값을 순서대로 노출한다", () => {
  assert.deepEqual(GRAPH_TRIGGER_VALUES, [
    "bar_close",
    "quote_tick",
    "session_open",
    "session_close",
    "order_fill",
    "position_closed",
  ]);
});

test("복수 평가 시점은 공통 전략 시작 가지를 각각 보존한다", () => {
  const next = setGraphTriggers(graph(), ["bar_close", "order_fill", "position_closed"]);
  assert.deepEqual(
    next.entrypoints.map((entrypoint) => entrypoint.trigger),
    ["bar_close", "order_fill", "position_closed"],
  );
  assert.equal(next.edges.filter((edge) => edge.target === "buy").length, 3);
  assert.equal(graphHasLiveOnlyTrigger(next.entrypoints), true);
});

test("구 단일 entryTrigger 저장본은 하나짜리 entrypoint로 정규화된다", () => {
  const legacy = graph();
  legacy.entrypoints = [];
  assert.deepEqual(normalizeGraphEntrypoints(legacy), [
    { id: "trigger_bar_close", trigger: "bar_close" },
  ]);
});
