import type {
  BuilderAlgorithmEntrypoint,
  BuilderAlgorithmGraph,
  BuilderGraphTrigger,
} from "@/types/builder";

export type TriggerRuntimeMode = "bar" | "native_event" | "derived_event";

export interface GraphTriggerDefinition {
  value: BuilderGraphTrigger;
  label: string;
  description: string;
  runtimeMode: TriggerRuntimeMode;
  backtest: "supported" | "live_only";
}

export const LIVE_ONLY_SIMULATION_BLOCK_REASON =
  "모의실행에서는 '실전 전용' 평가 시점이 포함된 잡을 시작할 수 없습니다";

/** UI and stored-document trigger contract. Rust keeps the same ordered values;
 * `tests/architecture/builder_wiring.py` prevents value and label drift. */
export const GRAPH_TRIGGER_DEFINITIONS: readonly GraphTriggerDefinition[] = [
  {
    value: "bar_close",
    label: "봉 마감",
    description:
      "완성된 봉만 사용해 평가합니다 — 선택한 시간봉이 하나 완성될 때마다 전략을 평가합니다.",
    runtimeMode: "bar",
    backtest: "supported",
  },
  {
    value: "quote_tick",
    label: "실시간 시세 갱신",
    description:
      "실시간 체결이 들어와 형성 중인 봉에 반영될 때마다 평가합니다. 짧은 시간에 몰린 체결은 봉 단위로 병합될 수 있습니다. (실전 전용)",
    runtimeMode: "native_event",
    backtest: "live_only",
  },
  {
    value: "session_open",
    label: "세션 시작",
    description:
      "정규장 개장 경계(기본 KRX 09:00)를 넘는 첫 봉에서 신규 진입을 허용합니다. 잡에서 고른 세션과는 별개의 기본 경계이며, 청산·위험관리 평가는 계속 동작합니다.",
    runtimeMode: "bar",
    backtest: "supported",
  },
  {
    value: "session_close",
    label: "세션 종료",
    description:
      "정규장 마감 경계(기본 KRX 15:30)를 넘는 첫 봉에서 신규 진입을 허용하는 트리거입니다. 이후 진입을 계속 막아두는 장치가 아닙니다.",
    runtimeMode: "bar",
    backtest: "supported",
  },
  {
    value: "order_fill",
    label: "주문 체결",
    description:
      "이 잡이 낸 주문의 새로운 실제 체결분을 잔고에 반영한 직후 전략을 다시 평가합니다. (실전 전용)",
    runtimeMode: "native_event",
    backtest: "live_only",
  },
  {
    value: "position_closed",
    label: "포지션 전량 청산",
    description:
      "이 잡의 매도 체결로 전략 보유 수량이 0이 되는 순간 한 번 더 평가합니다. '주문 체결'도 켜져 있으면 같은 체결에서 먼저 한 차례 평가됩니다. (실전 전용)",
    runtimeMode: "derived_event",
    backtest: "live_only",
  },
] as const;

export const GRAPH_TRIGGER_VALUES = GRAPH_TRIGGER_DEFINITIONS.map(
  (definition) => definition.value,
) as readonly BuilderGraphTrigger[];

export function isBuilderGraphTrigger(value: unknown): value is BuilderGraphTrigger {
  return (
    typeof value === "string" &&
    GRAPH_TRIGGER_VALUES.includes(value as BuilderGraphTrigger)
  );
}

export function normalizeGraphEntrypoints(
  graph: Pick<BuilderAlgorithmGraph, "entryTrigger" | "entrypoints" | "nodes">,
): BuilderAlgorithmEntrypoint[] {
  const valid = graph.entrypoints.filter(
    (entrypoint) =>
      entrypoint.id.trim() &&
      isBuilderGraphTrigger(entrypoint.trigger) &&
      graph.nodes.some(
        (node) =>
          node.kind === "trigger" &&
          node.id === entrypoint.id &&
          (node.data?.trigger ?? entrypoint.trigger) === entrypoint.trigger,
      ),
  );
  if (valid.length > 0) {
    return valid.filter(
      (entrypoint, index) =>
        valid.findIndex((candidate) => candidate.id === entrypoint.id) === index,
    );
  }
  const trigger = isBuilderGraphTrigger(graph.entryTrigger)
    ? graph.entryTrigger
    : "bar_close";
  const node = graph.nodes.find(
    (candidate) =>
      candidate.kind === "trigger" &&
      (candidate.data?.trigger ?? trigger) === trigger,
  );
  return [{ id: node?.id || `trigger_${trigger}`, trigger }];
}

export function graphTriggerDefinitions(
  entrypoints: readonly BuilderAlgorithmEntrypoint[],
) {
  const selected = new Set(entrypoints.map((entrypoint) => entrypoint.trigger));
  return GRAPH_TRIGGER_DEFINITIONS.filter((definition) => selected.has(definition.value));
}

export function graphHasLiveOnlyTrigger(entrypoints: readonly BuilderAlgorithmEntrypoint[]) {
  return graphTriggerDefinitions(entrypoints).some(
    (definition) => definition.backtest === "live_only",
  );
}

export function setGraphTriggers(
  graph: BuilderAlgorithmGraph,
  triggers: readonly BuilderGraphTrigger[],
): BuilderAlgorithmGraph {
  const selected = GRAPH_TRIGGER_VALUES.filter((trigger) => triggers.includes(trigger));
  const nextTriggers = selected.length > 0 ? selected : ["bar_close" as const];
  const priorByTrigger = new Map(
    normalizeGraphEntrypoints(graph).map((entrypoint) => [entrypoint.trigger, entrypoint]),
  );
  const entrypoints = nextTriggers.map(
    (trigger): BuilderAlgorithmEntrypoint =>
      priorByTrigger.get(trigger) || { id: `trigger_${trigger}`, trigger },
  );
  const selectedIds = new Set(entrypoints.map((entrypoint) => entrypoint.id));
  const priorTriggerIds = new Set(
    graph.nodes.filter((node) => node.kind === "trigger").map((node) => node.id),
  );
  const existingById = new Map(graph.nodes.map((node) => [node.id, node]));
  const nodes = [
    ...graph.nodes.filter((node) => node.kind !== "trigger"),
    ...entrypoints.map((entrypoint, index) =>
      existingById.get(entrypoint.id) || {
        id: entrypoint.id,
        kind: "trigger" as const,
        title:
          GRAPH_TRIGGER_DEFINITIONS.find((definition) => definition.value === entrypoint.trigger)
            ?.label || entrypoint.trigger,
        subtitle: "전략 평가 시작점",
        position: { x: 60, y: 90 + index * 110 },
        data: { mode: "trigger", trigger: entrypoint.trigger },
      },
    ),
  ];
  const commonTargets = graph.edges
    .filter((edge) => priorTriggerIds.has(edge.source) && edge.branch !== "loop")
    .map((edge) => ({ target: edge.target, label: edge.label, branch: edge.branch }))
    .filter(
      (edge, index, items) =>
        items.findIndex(
          (candidate) =>
            candidate.target === edge.target && candidate.branch === edge.branch,
        ) === index,
    );
  const edges = [
    ...graph.edges.filter(
      (edge) => !priorTriggerIds.has(edge.source) && !priorTriggerIds.has(edge.target),
    ),
    ...entrypoints.flatMap((entrypoint) =>
      commonTargets.map((edge, index) => ({
        id: `edge_${entrypoint.id}_${edge.target}_${index}`,
        source: entrypoint.id,
        target: edge.target,
        label: edge.label,
        branch: edge.branch,
      })),
    ),
  ].filter(
    (edge) =>
      selectedIds.has(edge.source) ||
      (!priorTriggerIds.has(edge.source) && !priorTriggerIds.has(edge.target)),
  );
  return {
    entryTrigger: entrypoints[0].trigger,
    entrypoints,
    nodes,
    edges,
  };
}
