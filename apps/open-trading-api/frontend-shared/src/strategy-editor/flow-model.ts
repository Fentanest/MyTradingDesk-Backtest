/**
 * Core model & round-trip helpers for the shared Strategy Flow Editor.
 * - Automatic serialization mode (`stage_builder` ↔ `algorithm_graph`):
 *   simple flows stay `stage_builder` (LEAN+Rust compatible; nested groups[] route to Rust).
 *   Adding state writes, ELSE-IF multi-branches, or free expression nodes upgrades
 *   to `algorithm_graph` automatically, and removing them downgrades cleanly.
 * - Preserves `ui.canvas` and unknown YAML fields on round-trip via `editDocument`.
 */
import yaml from "js-yaml";
import type { ParamValue } from "../strategy/file-types";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderAlgorithmNode,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderGraphTrigger,
  type BuilderIndicator,
  type BuilderState,
  type BuilderStateVariable,
} from "../strategy/builder-types";
import {
  createInitialAlgorithmState,
  deriveAlgorithmGraphFromLegacy,
  graphToStageBuilder,
} from "../strategy/algorithmGraph";
import { hasAnyCondition } from "../strategy/condition-group";
import { buildYamlStrategy, buildYamlString } from "../strategy/yamlSerializer";
import { parseYamlToBuilderState } from "../strategy/yamlImporter";
import { getIndicatorById } from "../strategy/constants";
import { isPlainObject } from "../utils/runtime-guards";
import { formatBooleanFormulaPreview, countConditionsDeep } from "./boolean-brackets";
import { formatConditionSummary, formatIndicatorChipLabel } from "./token-composer";

export { buildYamlString, parseYamlToBuilderState };

export type StarterKind = "trend" | "pullback" | "volatility_trailing" | "mean_reversion" | "blank";

export interface StarterCard {
  kind: StarterKind;
  title: string;
  description: string;
  badge: string;
}

export const STARTER_CARDS: readonly StarterCard[] = [
  {
    kind: "trend",
    title: "단기선이 장기선을 넘으면 매수",
    description: "5일선이 20일선을 위로 넘으면 매수하고 아래로 넘으면 청산합니다.",
    badge: "골든크로스",
  },
  {
    kind: "pullback",
    title: "상승 추세 눌림목 매수",
    description: "20일선이 60일선 위일 때 20일선까지 눌렸다가 회복하면 매수합니다.",
    badge: "눌림목",
  },
  {
    kind: "volatility_trailing",
    title: "20일 최고가 돌파 매수",
    description: "최근 20봉 고점을 돌파하면 매수하고 손절·추적 청산으로 보호합니다.",
    badge: "돌파",
  },
  {
    kind: "mean_reversion",
    title: "과매도 RSI 반등 매수",
    description: "RSI가 30 아래에서 위로 회복하면 매수하고 70 아래로 내려오면 청산합니다.",
    badge: "평균회귀",
  },
  {
    kind: "blank",
    title: "처음부터 직접 만들기",
    description: "빈 흐름도에서 지표·조건·보호 규칙을 직접 조립합니다.",
    badge: "빈 전략",
  },
];

export function generateStrategySlug(name: string, existingIds: readonly string[] = []): string {
  const existing = new Set(existingIds);
  const ascii = name
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "_")
    .replace(/^[^a-z0-9]+/, "")
    .replace(/_+/g, "_")
    .replace(/_+$/, "")
    .slice(0, 48);
  const base = ascii || "my_strategy";
  if (!existing.has(base)) return base;
  let seq = 2;
  while (existing.has(`${base}_${seq}`.slice(0, 64))) seq += 1;
  return `${base}_${seq}`.slice(0, 64);
}

export function buildUniqueIndicatorAlias(
  indicatorId: string,
  existing: readonly BuilderIndicator[],
): string {
  const aliases = new Set(existing.map((i) => i.alias));
  const clean = indicatorId.replace(/[^a-z0-9_]/gi, "_").toLowerCase();
  if (!aliases.has(clean)) return clean;
  let n = 2;
  while (aliases.has(`${clean}_${n}`)) n += 1;
  return `${clean}_${n}`;
}

export function createStarterState(kind: StarterKind, existingIds: readonly string[] = []): BuilderState {
  const makeInd = (
    id: string,
    indicatorId: string,
    alias: string,
    params: Record<string, ParamValue>,
    output = "value",
  ): BuilderIndicator => ({ id, indicatorId, alias, params, output });

  let name = "새 전략";
  let description = "흐름도 편집기로 설계한 전략";
  let category = "trend";
  let indicators: BuilderIndicator[] = [];
  let entry: BuilderConditionGroup = { logic: "AND", conditions: [] };
  let exit: BuilderConditionGroup = { logic: "AND", conditions: [] };
  const risk = JSON.parse(JSON.stringify(DEFAULT_RISK_MANAGEMENT)) as BuilderState["risk"];

  if (kind === "trend") {
    name = "골든크로스 전략";
    description = "단기 이동평균(5)이 장기 이동평균(20)을 상향 돌파하면 매수, 하향 이탈하면 청산";
    indicators = [
      makeInd("ind_sma_fast", "sma", "sma_fast", { period: 5, source: "close" }),
      makeInd("ind_sma_slow", "sma", "sma_slow", { period: 20, source: "close" }),
    ];
    entry = {
      logic: "AND",
      conditions: [
        {
          id: "c_entry_1",
          left: { type: "indicator", indicatorAlias: "sma_fast", indicatorOutput: "value" },
          operator: "cross_above",
          right: { type: "indicator", indicatorAlias: "sma_slow", indicatorOutput: "value" },
        },
      ],
    };
    exit = {
      logic: "AND",
      conditions: [
        {
          id: "c_exit_1",
          left: { type: "indicator", indicatorAlias: "sma_fast", indicatorOutput: "value" },
          operator: "cross_below",
          right: { type: "indicator", indicatorAlias: "sma_slow", indicatorOutput: "value" },
        },
      ],
    };
    risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 5 };
  } else if (kind === "pullback") {
    name = "상승 추세 눌림목";
    description = "20일선이 60일선 위일 때 종가가 20일선을 회복하면 매수";
    indicators = [
      makeInd("ind_sma20", "sma", "sma20", { period: 20, source: "close" }),
      makeInd("ind_sma60", "sma", "sma60", { period: 60, source: "close" }),
    ];
    entry = {
      logic: "AND",
      conditions: [
        {
          id: "c_entry_1",
          left: { type: "indicator", indicatorAlias: "sma20", indicatorOutput: "value" },
          operator: "greater_than",
          right: { type: "indicator", indicatorAlias: "sma60", indicatorOutput: "value" },
        },
        {
          id: "c_entry_2",
          left: { type: "price", priceField: "close" },
          operator: "cross_above",
          right: { type: "indicator", indicatorAlias: "sma20", indicatorOutput: "value" },
        },
      ],
    };
    exit = {
      logic: "AND",
      conditions: [
        {
          id: "c_exit_1",
          left: { type: "price", priceField: "close" },
          operator: "cross_below",
          right: { type: "indicator", indicatorAlias: "sma60", indicatorOutput: "value" },
        },
      ],
    };
    risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 5 };
    risk.takeProfit = { ...risk.takeProfit, enabled: true, percent: 12 };
  } else if (kind === "volatility_trailing") {
    name = "20일 최고가 돌파";
    description = "종가가 최근 20봉 최고가를 돌파하면 매수하고 추적 손절로 수익 보호";
    indicators = [makeInd("ind_hh20", "highest", "hh20", { period: 20, source: "high" })];
    entry = {
      logic: "AND",
      conditions: [
        {
          id: "c_entry_1",
          left: { type: "price", priceField: "close" },
          operator: "greater_than",
          right: { type: "indicator", indicatorAlias: "hh20", indicatorOutput: "value" },
        },
      ],
    };
    risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 5 };
    risk.trailingStop = { ...risk.trailingStop, enabled: true, percent: 8 };
  } else if (kind === "mean_reversion") {
    name = "RSI 과매도 반등";
    description = "RSI(14)가 30을 상향 돌파하면 매수, 70을 하향 이탈하면 청산";
    category = "mean_reversion";
    indicators = [makeInd("ind_rsi14", "rsi", "rsi14", { period: 14, source: "close" })];
    entry = {
      logic: "AND",
      conditions: [
        {
          id: "c_entry_1",
          left: { type: "indicator", indicatorAlias: "rsi14", indicatorOutput: "value" },
          operator: "cross_above",
          right: { type: "value", value: 30 },
        },
      ],
    };
    exit = {
      logic: "AND",
      conditions: [
        {
          id: "c_exit_1",
          left: { type: "indicator", indicatorAlias: "rsi14", indicatorOutput: "value" },
          operator: "cross_below",
          right: { type: "value", value: 70 },
        },
      ],
    };
    risk.stopLoss = { ...risk.stopLoss, enabled: true, percent: 6 };
  }

  const metadata = {
    id: generateStrategySlug(name, existingIds),
    name,
    description,
    category,
    tags: [] as string[],
    author: "user",
  };
  const seed = { metadata, indicators, entry, trading: { logic: "AND" as const, conditions: [] }, exit, risk };
  return {
    metadata,
    indicators,
    entry,
    trading: { logic: "AND", conditions: [] },
    exit,
    risk,
    positionSizing: JSON.parse(JSON.stringify(DEFAULT_POSITION_SIZING)),
    algorithm: createInitialAlgorithmState(seed),
  };
}

export interface FlowModeFeatures {
  requiresGraphMode: boolean;
  reasons: string[];
  stateUpdateNodes: BuilderAlgorithmNode[];
  expressionNodes: BuilderAlgorithmNode[];
  elseIfNodes: BuilderAlgorithmNode[];
  hasNonBarCloseTrigger: boolean;
}

export function isOverlayNode(node: BuilderAlgorithmNode): boolean {
  return (
    node.id.startsWith("state_write_") ||
    node.id.startsWith("expr_") ||
    node.id.startsWith("else_cond_") ||
    node.id.startsWith("else_act_")
  );
}

export function detectFlowFeatures(state: BuilderState): FlowModeFeatures {
  const nodes = state.algorithm?.graph?.nodes ?? [];
  const stateUpdateNodes = nodes.filter(
    (node) => node.id.startsWith("state_write_") || (node.kind === "state" && node.data?.state_action !== undefined),
  );
  const expressionNodes = nodes.filter(
    (node) => node.id.startsWith("expr_") || (node.kind === "condition" && node.data?.mode === "expression" && !node.id.startsWith("else_cond_")),
  );
  const elseIfNodes = nodes.filter((node) => node.id.startsWith("else_cond_"));
  const entrypoints = state.algorithm?.graph?.entrypoints ?? [];
  const hasNonBarCloseTrigger =
    (state.algorithm?.graph?.entryTrigger !== undefined &&
      state.algorithm.graph.entryTrigger !== "bar_close") ||
    entrypoints.some((ep) => ep.trigger !== "bar_close") ||
    entrypoints.length > 1;

  const reasons: string[] = [];
  if (stateUpdateNodes.length > 0) reasons.push(`상태 변수 저장(${stateUpdateNodes.length}개)`);
  if (expressionNodes.length > 0) reasons.push(`자유 수식 조건(${expressionNodes.length}개)`);
  if (elseIfNodes.length > 0) reasons.push(`ELSE IF 분기(${elseIfNodes.length}개)`);
  if (hasNonBarCloseTrigger) reasons.push("확장 평가 시점");

  return {
    requiresGraphMode: reasons.length > 0,
    reasons,
    stateUpdateNodes,
    expressionNodes,
    elseIfNodes,
    hasNonBarCloseTrigger,
  };
}

/**
 * Automatically chooses `stage_builder` vs `algorithm_graph` based on actual
 * constructs used in the flow, preserving `ui.canvas` metadata.
 * When upgraded via flow-editor overlay nodes, rebuilds the base graph from
 * stage fields and re-attaches overlay nodes/edges so edits stay synchronized.
 */
export function syncBuilderModeAndGraph(state: BuilderState): BuilderState {
  const features = detectFlowFeatures(state);
  const currentCanvas = state.algorithm.canvas;
  const currentTrigger = state.algorithm.graph.entryTrigger ?? "bar_close";
  const currentEntrypoints =
    state.algorithm.graph.entrypoints?.length > 0
      ? state.algorithm.graph.entrypoints
      : [{ id: `trigger_${currentTrigger}`, trigger: currentTrigger }];

  const baseGraph = deriveAlgorithmGraphFromLegacy({
    metadata: state.metadata,
    indicators: state.indicators,
    entry: state.entry,
    trading: state.trading,
    exit: state.exit,
    risk: state.risk,
  });

  if (features.requiresGraphMode) {
    const baseNodeIds = new Set(baseGraph.nodes.map((n) => n.id));
    const currentNodes = state.algorithm.graph.nodes;
    const overlayNodes = currentNodes.filter(isOverlayNode);
    const hasForeignCustomNode = currentNodes.some((n) => !baseNodeIds.has(n.id) && !isOverlayNode(n));

    if (!hasForeignCustomNode && overlayNodes.length > 0) {
      const overlayIds = new Set(overlayNodes.map((n) => n.id));
      const overlayEdges = state.algorithm.graph.edges.filter(
        (e) => overlayIds.has(e.source) || overlayIds.has(e.target),
      );
      const triggerSyncedNodes = baseGraph.nodes.map((n) =>
        n.kind === "trigger" && n.id === "trigger_bar_close" && currentTrigger !== "bar_close"
          ? { ...n, id: `trigger_${currentTrigger}`, data: { trigger: currentTrigger } }
          : n,
      );
      const triggerRemappedEdges = baseGraph.edges.map((e) =>
        e.source === "trigger_bar_close" && currentTrigger !== "bar_close"
          ? { ...e, source: `trigger_${currentTrigger}` }
          : e,
      );
      return {
        ...state,
        algorithm: {
          ...state.algorithm,
          builderMode: "algorithm_graph",
          canvas: currentCanvas,
          graph: {
            entryTrigger: currentTrigger,
            entrypoints: currentEntrypoints,
            nodes: [...triggerSyncedNodes, ...overlayNodes],
            edges: [...triggerRemappedEdges, ...overlayEdges],
          },
        },
      };
    }

    return {
      ...state,
      algorithm: {
        ...state.algorithm,
        builderMode: "algorithm_graph",
        canvas: currentCanvas,
        graph: {
          ...state.algorithm.graph,
          entryTrigger: currentTrigger,
          entrypoints: currentEntrypoints,
        },
      },
    };
  }

  if (state.algorithm.builderMode === "algorithm_graph") {
    const candidate: BuilderState = {
      ...state,
      algorithm: {
        ...state.algorithm,
        builderMode: "stage_builder",
        canvas: currentCanvas,
        graph: {
          ...baseGraph,
          entryTrigger: currentTrigger,
          entrypoints: currentEntrypoints,
        },
      },
    };
    const checked = graphToStageBuilder(state);
    if (!checked.ok) {
      return state;
    }
    return candidate;
  }

  return {
    ...state,
    algorithm: {
      ...state.algorithm,
      builderMode: "stage_builder",
      canvas: currentCanvas,
      graph: {
        ...baseGraph,
        entryTrigger: currentTrigger,
        entrypoints: currentEntrypoints,
      },
    },
  };
}

export function setTriggerSelection(
  state: BuilderState,
  trigger: BuilderGraphTrigger,
): BuilderState {
  const next: BuilderState = {
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        entryTrigger: trigger,
        entrypoints: [{ id: `trigger_${trigger}`, trigger }],
      },
    },
  };
  return syncBuilderModeAndGraph(next);
}

/** Uses only Rust parser_normalization.rs allowlisted keys for "state" nodes. */
export function upsertStateVariableWrite(
  state: BuilderState,
  stage: "entry" | "exit",
  variableName: string,
  expression: string,
): BuilderState {
  const nodeId = `state_write_${stage}_${variableName}`;
  const nodes = [...state.algorithm.graph.nodes];
  const idx = nodes.findIndex((n) => n.id === nodeId);
  const node: BuilderAlgorithmNode = {
    id: nodeId,
    kind: "state",
    title: `${variableName} = ${expression}`,
    position: { x: 960, y: stage === "entry" ? 180 : 480 },
    data: {
      state_action: "write",
      variable: variableName,
      write_mode: "overwrite",
      write_expression: expression,
    },
  };
  if (idx >= 0) nodes[idx] = node;
  else nodes.push(node);

  const edgeId = `edge_write_${stage}_${variableName}`;
  const sourceId = stage === "entry" ? "entry_group" : "exit_group";
  const edges = state.algorithm.graph.edges.some((e) => e.id === edgeId)
    ? state.algorithm.graph.edges
    : [...state.algorithm.graph.edges, { id: edgeId, source: sourceId, target: nodeId, branch: "true" as const }];

  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: { ...state.algorithm.graph, nodes, edges },
    },
  });
}

export function removeStateVariableWrite(state: BuilderState, nodeId: string): BuilderState {
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        nodes: state.algorithm.graph.nodes.filter((n) => n.id !== nodeId),
        edges: state.algorithm.graph.edges.filter((e) => e.source !== nodeId && e.target !== nodeId),
      },
    },
  });
}

/**
 * Represents ELSE IF using Rust-native "condition" + "action" nodes attached
 * to the "false" branch of `${stage}_group`. Only allowlisted node.data keys
 * from parser_normalization.rs are emitted.
 */
export function upsertElseIfBranch(
  state: BuilderState,
  stage: "entry" | "exit",
  branchId: string,
  expression: string,
  action: "buy" | "sell" | "wait",
): BuilderState {
  const condExpr = expression.trim() || "true";
  const condNodeId = `else_cond_${stage}_${branchId}`;
  const actNodeId = `else_act_${stage}_${branchId}`;
  const nodes = state.algorithm.graph.nodes.filter((n) => n.id !== condNodeId && n.id !== actNodeId);
  const edges = state.algorithm.graph.edges.filter(
    (e) =>
      e.source !== condNodeId &&
      e.target !== condNodeId &&
      e.source !== actNodeId &&
      e.target !== actNodeId,
  );

  const condNode: BuilderAlgorithmNode = {
    id: condNodeId,
    kind: "condition",
    title:
      action === "wait"
        ? "아니면 대기 (행동 안 함)"
        : `ELSE IF ${action === "buy" ? "매수" : "청산"}: ${condExpr}`,
    position: { x: 840, y: stage === "entry" ? 210 : 510 },
    data: {
      mode: "expression",
      expression: condExpr,
    },
  };
  nodes.push(condNode);
  edges.push({
    id: `edge_else_false_${stage}_${branchId}`,
    source: stage === "entry" ? "entry_group" : "exit_group",
    target: condNodeId,
    branch: "false",
  });

  if (action === "buy" || action === "sell") {
    nodes.push({
      id: actNodeId,
      kind: "action",
      title: action === "buy" ? "보조 매수" : "보조 청산",
      position: { x: 1120, y: stage === "entry" ? 210 : 510 },
      data: { action },
    });
    edges.push({
      id: `edge_else_act_${stage}_${branchId}`,
      source: condNodeId,
      target: actNodeId,
      branch: "true",
    });
  }

  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: { ...state.algorithm.graph, nodes, edges },
    },
  });
}

export function removeElseIfBranch(state: BuilderState, condNodeId: string): BuilderState {
  const actNodeId = condNodeId.startsWith("else_cond_")
    ? `else_act_${condNodeId.slice("else_cond_".length)}`
    : null;
  const drop = new Set<string>([condNodeId, ...(actNodeId ? [actNodeId] : [])]);
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        nodes: state.algorithm.graph.nodes.filter((n) => !drop.has(n.id)),
        edges: state.algorithm.graph.edges.filter((e) => !drop.has(e.source) && !drop.has(e.target)),
      },
    },
  });
}

/** Uses only Rust parser_normalization.rs allowlisted keys for "condition" nodes. */
export function addExpressionConditionNode(
  state: BuilderState,
  stage: "entry" | "exit",
  expression: string,
  title?: string,
): BuilderState {
  const nodeId = `expr_${stage}_${Date.now().toString(36)}`;
  const node: BuilderAlgorithmNode = {
    id: nodeId,
    kind: "condition",
    title: title || expression,
    position: { x: 560, y: stage === "entry" ? 160 : 440 },
    data: { mode: "expression", expression },
  };
  const groupId = `${stage}_group`;
  const triggerId = state.algorithm.graph.entrypoints?.[0]?.id ?? "trigger_bar_close";
  const incomingSource =
    stage === "exit" && state.algorithm.graph.nodes.some((n) => n.id === "position_state")
      ? "position_state"
      : triggerId;
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        nodes: [...state.algorithm.graph.nodes, node],
        edges: [
          ...state.algorithm.graph.edges,
          { id: `edge_${incomingSource}_${nodeId}`, source: incomingSource, target: nodeId, branch: "default" },
          { id: `edge_${nodeId}_${groupId}`, source: nodeId, target: groupId, branch: "default" },
        ],
      },
    },
  });
}

export function removeGraphNode(state: BuilderState, nodeId: string): BuilderState {
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        nodes: state.algorithm.graph.nodes.filter((n) => n.id !== nodeId),
        edges: state.algorithm.graph.edges.filter((e) => e.source !== nodeId && e.target !== nodeId),
      },
    },
  });
}

export function addStateVariable(
  state: BuilderState,
  rawName: string,
  valueType: BuilderStateVariable["valueType"],
  initialValue: ParamValue,
): BuilderState {
  const cleanName = rawName.trim().replace(/[^a-zA-Z0-9_]/g, "_") || "flag";
  const existing = state.algorithm.stateVariables;
  if (existing.some((v) => v.name === cleanName)) return state;
  const variable: BuilderStateVariable = {
    id: `state_${cleanName}`,
    name: cleanName,
    valueType,
    initialValue,
    // Fixed per-symbol scope per product decision
    scope: "per_symbol",
  };
  return {
    ...state,
    stateScope: "per_symbol",
    algorithm: {
      ...state.algorithm,
      stateVariables: [...existing, variable],
    },
  };
}

export function createIndicatorInstance(
  indicatorId: string,
  existing: readonly BuilderIndicator[],
  overrideParams?: Record<string, ParamValue>,
): BuilderIndicator | null {
  const def = getIndicatorById(indicatorId);
  if (!def) return null;
  const params: Record<string, ParamValue> = {};
  for (const p of def.params) {
    params[p.name] = overrideParams?.[p.name] ?? p.default;
  }
  const alias = buildUniqueIndicatorAlias(indicatorId, existing);
  return {
    id: `ind_${alias}`,
    indicatorId: def.id,
    alias,
    params,
    output: def.defaultOutput,
  };
}

export function cloneStrategyWithNewId(
  state: BuilderState,
  existingIds: readonly string[],
): BuilderState {
  const copyName = `${state.metadata.name} 복사본`;
  const nextId = generateStrategySlug(`${state.metadata.id}_copy`, existingIds);
  const cloned = JSON.parse(JSON.stringify(state)) as BuilderState;
  cloned.metadata = {
    ...cloned.metadata,
    id: nextId,
    name: copyName,
    author: cloned.metadata.author || "user",
  };
  return cloned;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function patchYamlTree(original: unknown, before: unknown, after: unknown): unknown {
  if (same(before, after)) return original;
  if (Array.isArray(before) && Array.isArray(after)) {
    const originals = Array.isArray(original) ? original : [];
    const identity = (v: unknown) => (isPlainObject(v) ? v.id ?? v.alias ?? v.name : undefined);
    return after.map((value, i) => {
      const id = identity(value);
      const oldIndex = id === undefined ? i : before.findIndex((v) => identity(v) === id);
      return oldIndex < 0 ? value : patchYamlTree(originals[oldIndex], before[oldIndex], value);
    });
  }
  if (isPlainObject(before) && isPlainObject(after)) {
    const result: Record<string, unknown> = { ...(isPlainObject(original) ? original : {}) };
    for (const name of new Set([...Object.keys(before), ...Object.keys(after)])) {
      if (same(before[name], after[name])) continue;
      if (after[name] === undefined) delete result[name];
      else result[name] = patchYamlTree(result[name], before[name], after[name]);
    }
    return result;
  }
  return after;
}

/**
 * Patches only fields modified by the visual editor onto the original YAML AST,
 * keeping existing `ui.canvas` coordinates and unknown extension fields intact.
 */
export function editFlowDocument(
  originalSource: string,
  baseline: BuilderState,
  current: BuilderState,
): string {
  if (same(baseline, current)) return originalSource;
  const loaded = yaml.load(originalSource);
  const patched = patchYamlTree(loaded, buildYamlStrategy(baseline), buildYamlStrategy(current));
  return yaml.dump(patched, { noRefs: true, lineWidth: -1 });
}

export function summarizeFlowIntent(state: BuilderState): string {
  const parts: string[] = [];
  const tf = state.watchBot?.signal_timeframe ?? state.signalTimeframe ?? "1d";
  parts.push(`${tf} 기준`);

  if (hasAnyCondition(state.entry)) {
    const entryText = formatBooleanFormulaPreview(state.entry, (c) =>
      formatConditionSummary(c, state.indicators, state.algorithm.runtimeParams),
    );
    const orderType = state.strategyOrder?.type;
    const orderLabel = orderType === "limit" ? "지정가 매수" : orderType === "stop" ? "역지정가 매수" : "매수";
    parts.push(`${entryText} → ${orderLabel}`);
  } else {
    parts.push("진입 조건 미설정");
  }

  if (hasAnyCondition(state.exit)) {
    const exitText = formatBooleanFormulaPreview(state.exit, (c) =>
      formatConditionSummary(c, state.indicators, state.algorithm.runtimeParams),
    );
    parts.push(`청산: ${exitText}`);
  }

  const tradingCount = countConditionsDeep(state.trading);
  if (tradingCount > 0) parts.push(`분할매매 ${tradingCount}건`);

  const riskBits: string[] = [];
  if (state.risk.stopLoss.enabled) {
    riskBits.push(
      state.risk.stopLoss.basis === "atr"
        ? `손절 ATR×${state.risk.stopLoss.atrMultiplier ?? 2}`
        : `손절 ${state.risk.stopLoss.percent}%`,
    );
  }
  if (state.risk.trailingStop.enabled) riskBits.push(`추적 ${state.risk.trailingStop.percent}%`);
  if (state.risk.takeProfit.enabled) riskBits.push(`익절 ${state.risk.takeProfit.percent}%`);
  if (state.risk.timeStop.enabled && state.risk.timeStop.maxBars) {
    riskBits.push(`${state.risk.timeStop.maxBars}봉 청산`);
  }
  if (riskBits.length > 0) parts.push(`보호(${riskBits.join(", ")})`);

  if (parts.length === 1 && state.indicators.length > 0) {
    parts.push(`지표 ${state.indicators.map(formatIndicatorChipLabel).join(", ")}`);
  }
  return parts.join(" · ");
}
