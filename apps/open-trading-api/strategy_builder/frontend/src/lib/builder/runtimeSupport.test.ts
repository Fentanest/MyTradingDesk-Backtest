import assert from "node:assert/strict";
import test from "node:test";

import type { BuilderAlgorithmGraph } from "@/types/builder";
import {
  GRAPH_TRIGGER_VALUES,
  GRAPH_TRIGGER_DEFINITIONS,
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

test("평가 시점 여섯 개는 확정 문구와 저장 순서를 유지한다", () => {
  assert.deepEqual(
    GRAPH_TRIGGER_DEFINITIONS.map(({ value, description }) => [value, description]),
    [
      ["bar_close", "완성된 봉만 사용해 평가합니다 — 선택한 시간봉이 하나 완성될 때마다 전략을 평가합니다."],
      ["quote_tick", "실시간 체결이 들어와 형성 중인 봉에 반영될 때마다 평가합니다. 짧은 시간에 몰린 체결은 봉 단위로 병합될 수 있습니다. (실전 전용)"],
      ["session_open", "정규장 개장 경계(기본 KRX 09:00)를 넘는 첫 봉에서 신규 진입을 허용합니다. 잡에서 고른 세션과는 별개의 기본 경계이며, 청산·위험관리 평가는 계속 동작합니다."],
      ["session_close", "정규장 마감 경계(기본 KRX 15:30)를 넘는 첫 봉에서 신규 진입을 허용하는 트리거입니다. 이후 진입을 계속 막아두는 장치가 아닙니다."],
      ["order_fill", "이 잡이 낸 주문의 새로운 실제 체결분을 잔고에 반영한 직후 전략을 다시 평가합니다. (실전 전용)"],
      ["position_closed", "이 잡의 매도 체결로 전략 보유 수량이 0이 되는 순간 한 번 더 평가합니다. '주문 체결'도 켜져 있으면 같은 체결에서 먼저 한 차례 평가됩니다. (실전 전용)"],
    ],
  );
});
