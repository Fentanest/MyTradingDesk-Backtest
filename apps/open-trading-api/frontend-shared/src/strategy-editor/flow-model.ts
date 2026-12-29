/**
 * Core model & round-trip helpers for the shared Strategy Flow Editor.
 * - Automatic serialization mode (`stage_builder` ↔ `algorithm_graph`):
 *   simple flows stay `stage_builder` (LEAN+Rust compatible; nested groups[] route to Rust).
 *   Adding state writes, ELSE-IF multi-branches, free expression nodes, or non-bar_close
 *   triggers upgrades to a COMPLETE, executable `algorithm_graph` rebuilt cleanly on every
 *   edit (including `entry_position_gate`, `trading_window`, active `risk_*` nodes wired to
 *   `action_sell`, sequential `ELSE IF` chains, and post-action `state_write_*` chains).
 * - Removing the last advanced feature downgrades cleanly back to `stage_builder`.
 * - Preserves `ui.canvas` and unknown YAML fields on round-trip via `editFlowDocument`.
 * - Detects foreign custom graphs (`hasUnmergeableForeignGraph`) so visual edits never
 *   silently clobber or get swallowed by hand-crafted graphs.
 */
import yaml from "js-yaml";
import type { ParamValue } from "../strategy/file-types";
import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type BuilderAlgorithmGraph,
  type BuilderAlgorithmNode,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderGraphTrigger,
  type BuilderIndicator,
  type BuilderState,
  type BuilderStateVariable,
  type ConditionOperand,
} from "../strategy/builder-types";
import {
  STAGE_ACTION_NODE_IDS,
  STAGE_GROUP_NODE_IDS,
  buildConditionNode,
  createInitialAlgorithmState,
  deriveAlgorithmGraphFromLegacy,
  graphToStageBuilder,
  hasActiveStageAction,
  stageActionNodeData,
} from "../strategy/algorithmGraph";
import { CANDLESTICK_IDS, getIndicatorById } from "../strategy/constants";
import { groupHasContent, hasAnyCondition, walkConditionGroup } from "../strategy/condition-group";
import { buildYamlStrategy, buildYamlString } from "../strategy/yamlSerializer";
import { parseYamlToBuilderState } from "../strategy/yamlImporter";
import { canonicalizeHhmm, operator_normalization } from "../strategy/yamlNormalization";
import { resolveParamRef } from "../strategy/resolveParamRef";
import { isPlainObject } from "../utils/runtime-guards";
import { formatBooleanFormulaPreview, countConditionsDeep, filterConditionsDeep } from "./boolean-brackets";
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

export function sanitizeStateVariableName(rawName: string): string {
  const clean = rawName
    .trim()
    .replace(/[^a-zA-Z0-9_]/g, "_")
    .replace(/_+/g, "_")
    .replace(/^_+|_+$/g, "");
  if (!clean) return "flag";
  return /^[0-9]/.test(clean) ? `v_${clean}` : clean;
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

const FIXED_MANAGED_NODE_IDS = new Set([
  "action_buy",
  "action_manage",
  "action_sell",
  "action_scale_in",
  "action_scale_out",
  "state_position",
  "entry_position_gate",
  "trading_window",
  "risk_rules",
  "risk_stop_loss",
  "risk_take_profit",
  "risk_trailing_stop",
  "risk_break_even",
  "risk_time_stop",
]);

export function isOverlayNode(node: BuilderAlgorithmNode): boolean {
  return (
    node.id.startsWith("state_write_") ||
    node.id.startsWith("expr_") ||
    node.id.startsWith("else_cond_") ||
    node.id.startsWith("else_act_")
  );
}

export function isManagedFlowEditorNode(node: BuilderAlgorithmNode): boolean {
  if (isOverlayNode(node) || FIXED_MANAGED_NODE_IDS.has(node.id)) return true;
  if (node.kind === "trigger" && node.id.startsWith("trigger_")) return true;
  if (node.kind === "indicator" && node.id.startsWith("indicator_")) return true;
  if (/^condition_(entry|trading|exit)_group(_\d+)*$/.test(node.id)) return true;
  if (/^condition_trading_(scale_in|scale_out)_group(_\d+)*$/.test(node.id)) return true;
  if (/^(entry|trading|exit)_condition_/.test(node.id)) return true;
  if (/^trading_(scale_in|scale_out)_condition_/.test(node.id)) return true;
  if (/^action_(entry|trading|exit)_/.test(node.id)) return true;
  return false;
}

function stripUndefined(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(stripUndefined);
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value as Record<string, unknown>).sort()) {
      const v = (value as Record<string, unknown>)[key];
      if (v !== undefined) out[key] = stripUndefined(v);
    }
    return out;
  }
  return value;
}

function canonicalJson(value: unknown): string {
  return JSON.stringify(stripUndefined(value)) ?? "null";
}

function conditionNodePrefix(node: BuilderAlgorithmNode): string | null {
  if (node.kind !== "condition" || (node.data?.mode !== undefined && node.data.mode !== "condition")) {
    return null;
  }
  const match = node.id.match(/^(entry|exit|trading|trading_scale_in|trading_scale_out)_condition_/);
  return match ? `${match[1]}_condition` : null;
}

function canonicalizeOperandDataForEquivalence(
  prefix: "left" | "right" | "low" | "high",
  raw: Record<string, unknown>,
  indicatorOutputsByAlias: ReadonlyMap<string, string>,
): Record<string, unknown> {
  const type = raw[`${prefix}_type`];
  if (typeof type !== "string") return {};
  const out: Record<string, unknown> = { [`${prefix}_type`]: type };
  if (type === "price") {
    out[`${prefix}_price_field`] = raw[`${prefix}_price_field`] || "close";
    const target = raw[`${prefix}_series_target`];
    if (target !== undefined && target !== "self") out[`${prefix}_series_target`] = target;
    const tf = raw[`${prefix}_series_timeframe`];
    if (tf !== undefined && tf !== "context") out[`${prefix}_series_timeframe`] = tf;
  } else if (type === "indicator") {
    const alias = raw[`${prefix}_indicator_alias`];
    if (typeof alias === "string" && alias.length > 0) out[`${prefix}_indicator_alias`] = alias;
    const defaultOutput = typeof alias === "string" && alias.length > 0 ? indicatorOutputsByAlias.get(alias) : undefined;
    out[`${prefix}_output`] = raw[`${prefix}_output`] || defaultOutput || "value";
    const target = raw[`${prefix}_series_target`];
    if (target !== undefined && target !== "self") out[`${prefix}_series_target`] = target;
    const tf = raw[`${prefix}_series_timeframe`];
    if (tf !== undefined && tf !== "context") out[`${prefix}_series_timeframe`] = tf;
  } else if (type === "value") {
    const val = raw[`${prefix}_value`];
    if (val !== undefined && val !== null) out[`${prefix}_value`] = val;
  } else if (type === "fundamental") {
    const field = raw[`${prefix}_fundamental_field`];
    if (typeof field === "string" && field.length > 0) out[`${prefix}_fundamental_field`] = field;
  } else if (type === "session") {
    const field = raw[`${prefix}_session_field`];
    if (typeof field === "string" && field.length > 0) out[`${prefix}_session_field`] = field;
  } else if (type === "event") {
    const field = raw[`${prefix}_event_field`];
    if (typeof field === "string" && field.length > 0) out[`${prefix}_event_field`] = field;
  } else if (type === "calendar") {
    const field = raw[`${prefix}_calendar_field`];
    if (typeof field === "string" && field.length > 0) out[`${prefix}_calendar_field`] = field;
  } else {
    const prefixWithUnderscore = `${prefix}_`;
    for (const [k, v] of Object.entries(raw)) {
      if (k.startsWith(prefixWithUnderscore) && v !== undefined) out[k] = v;
    }
  }
  return out;
}

function canonicalIndicatorId(rawId: string): string {
  if (CANDLESTICK_IDS.has(rawId)) return `candle_${rawId}`;
  if (rawId.startsWith("candle_")) return rawId;
  return String(resolveParamRef("strategy.indicators[].id", rawId, []).value ?? rawId);
}

function canonicalizeNodeDataForEquivalence(
  kind: BuilderAlgorithmNode["kind"],
  data: BuilderAlgorithmNode["data"] | undefined,
  indicatorOutputsByAlias: ReadonlyMap<string, string>,
  risk: BuilderState["risk"],
): unknown {
  const raw: Record<string, unknown> = isPlainObject(data) ? data : {};
  if (kind === "indicator") {
    const indId = typeof raw.indicator_id === "string" ? canonicalIndicatorId(raw.indicator_id) : "";
    const out: Record<string, unknown> = {
      ...raw,
      mode: "indicator",
      ...(indId ? { indicator_id: indId } : {}),
      output: raw.output || "value",
    };
    if (indId === "beta" || indId === "alpha") {
      out.benchmark_target = raw.benchmark_target ?? "auto";
    }
    if (out.series_target === "self") delete out.series_target;
    if (out.series_timeframe === "context") delete out.series_timeframe;
    return stripUndefined(out);
  }
  if (kind === "condition") {
    if (raw.mode === "logic_group" || raw.mode === "expression") {
      const out: Record<string, unknown> = { ...raw };
      if (out.negate === true) out.negate = true;
      else delete out.negate;
      return stripUndefined(out);
    }
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(raw)) {
      if (/^(left|right|low|high)_/.test(k)) continue;
      out[k] = v;
    }
    out.mode = "condition";
    let operator = raw.operator;
    if (typeof operator === "string") {
      try {
        operator = operator_normalization(operator, "condition.operator");
      } catch {
        // preserve raw invalid operator
      }
    }
    if (operator !== undefined) out.operator = operator;
    Object.assign(out, canonicalizeOperandDataForEquivalence("left", raw, indicatorOutputsByAlias));
    if (operator === "between") {
      out.right_type = "value";
      out.right_value = 0;
      delete out.compare_scalar;
      delete out.compare_operation;
      delete out.lookback_bars;
      Object.assign(out, canonicalizeOperandDataForEquivalence("low", raw, indicatorOutputsByAlias));
      Object.assign(out, canonicalizeOperandDataForEquivalence("high", raw, indicatorOutputsByAlias));
    } else if (operator === "rising" || operator === "falling") {
      out.right_type = "value";
      out.right_value = 0;
      delete out.compare_scalar;
      delete out.compare_operation;
    } else {
      delete out.lookback_bars;
      Object.assign(out, canonicalizeOperandDataForEquivalence("right", raw, indicatorOutputsByAlias));
    }
    if (out.negate === true) out.negate = true;
    else delete out.negate;
    if (out.series_target === "self") delete out.series_target;
    if (out.series_timeframe === "context") delete out.series_timeframe;
    if (out.candle_reference === "last_closed" && out.candle_offset_bars === undefined) {
      delete out.candle_reference;
    }
    return stripUndefined(out);
  }
  if (kind === "risk") {
    const out: Record<string, unknown> = { ...raw };
    if (out.rule === "time_stop" && out.max_bars === undefined && (risk.timeStop.maxBars ?? 0) >= 1) {
      out.max_bars = risk.timeStop.maxBars;
    }
    return stripUndefined(out);
  }
  if (kind === "action") {
    const out: Record<string, unknown> = { ...raw };
    if (
      out.sizing_basis === "strategy_default" &&
      (out.sizing_value === undefined || out.sizing_value === 1)
    ) {
      delete out.sizing_value;
    }
    return stripUndefined(out);
  }
  return stripUndefined(raw);
}

function normalizeGraphForEquivalence(graph: BuilderAlgorithmGraph, state: BuilderState): string {
  const indicatorOutputsByAlias = new Map<string, string>();
  for (const ind of state.indicators) {
    indicatorOutputsByAlias.set(ind.alias, ind.output || "value");
  }

  const incomingByNode = new Map<string, string[]>();
  const outgoingByNode = new Map<string, string[]>();
  for (const edge of graph.edges) {
    const branch = edge.branch ?? "default";
    const inc = incomingByNode.get(edge.target) ?? [];
    inc.push(`${edge.source}:${branch}`);
    incomingByNode.set(edge.target, inc);
    const out = outgoingByNode.get(edge.source) ?? [];
    out.push(`${edge.target}:${branch}`);
    outgoingByNode.set(edge.source, out);
  }

  // Canonicalize ephemeral condition node IDs (which regenerate on YAML import)
  // using their stage prefix, wiring, and canonical data so saved editor graphs
  // remain recognized on reload while any value/wiring divergence is caught.
  const idMap = new Map<string, string>();
  const conditionBuckets = new Map<string, BuilderAlgorithmNode[]>();
  for (const node of graph.nodes) {
    const prefix = conditionNodePrefix(node);
    if (!prefix) {
      idMap.set(node.id, node.id);
      continue;
    }
    const inc = [...(incomingByNode.get(node.id) ?? [])].sort();
    const out = [...(outgoingByNode.get(node.id) ?? [])].sort();
    const sig = canonicalJson({
      prefix,
      data: canonicalizeNodeDataForEquivalence(node.kind, node.data, indicatorOutputsByAlias, state.risk),
      inc,
      out,
    });
    const bucket = conditionBuckets.get(sig) ?? [];
    bucket.push(node);
    conditionBuckets.set(sig, bucket);
  }
  const sortedSigs = [...conditionBuckets.keys()].sort();
  sortedSigs.forEach((sig, sigIdx) => {
    const bucket = conditionBuckets.get(sig)!;
    bucket.forEach((node, dupIdx) => {
      idMap.set(node.id, `__cond_${sigIdx}_${dupIdx}`);
    });
  });

  const nodes = graph.nodes
    .map((node) => ({
      id: idMap.get(node.id) ?? node.id,
      kind: node.kind,
      data: canonicalJson(
        canonicalizeNodeDataForEquivalence(node.kind, node.data, indicatorOutputsByAlias, state.risk),
      ),
    }))
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));

  const edges = graph.edges
    .map((edge) => ({
      source: idMap.get(edge.source) ?? edge.source,
      target: idMap.get(edge.target) ?? edge.target,
      branch: edge.branch ?? "default",
    }))
    .sort((a, b) => {
      const ka = `${a.source}->${a.target}->${a.branch}`;
      const kb = `${b.source}->${b.target}->${b.branch}`;
      return ka < kb ? -1 : ka > kb ? 1 : 0;
    });

  return canonicalJson({
    entryTrigger: graph.entryTrigger ?? "bar_close",
    entrypoints: (graph.entrypoints ?? []).map((ep) => ({ id: ep.id, trigger: ep.trigger })),
    nodes,
    edges,
  });
}

function normalizeOperandForEquivalence(op: ConditionOperand | undefined): unknown {
  if (!op) return undefined;
  return stripUndefined({
    ...op,
    ...(op.type === "indicator" ? { indicatorOutput: op.indicatorOutput || "value" } : {}),
  });
}

function normalizeConditionForEquivalence(cond: BuilderCondition): unknown {
  const { id: _id, rhsKey: _rhsKey, sourceSeriesTimeframe: _sst, left, right, low, high, ...rest } = cond;
  return stripUndefined({
    ...rest,
    left: normalizeOperandForEquivalence(left),
    right: normalizeOperandForEquivalence(right),
    ...(low ? { low: normalizeOperandForEquivalence(low) } : {}),
    ...(high ? { high: normalizeOperandForEquivalence(high) } : {}),
  });
}

function normalizeGroupForEquivalence(group: BuilderConditionGroup | undefined): unknown {
  if (!group || !groupHasContent(group)) return { logic: "AND", conditions: [] };
  return {
    logic: group.logic,
    ...(group.negate ? { negate: true } : {}),
    conditions: group.conditions.map(normalizeConditionForEquivalence),
    ...(group.groups?.length ? { groups: group.groups.map(normalizeGroupForEquivalence) } : {}),
  };
}

function normalizeIndicatorForEquivalence(ind: BuilderIndicator): unknown {
  const { id: _id, displayName: _dn, ...rest } = ind;
  return stripUndefined({ ...rest, output: rest.output || "value" });
}

function hasStructuralForeignGraph(state: BuilderState): boolean {
  if (state.algorithm?.builderMode !== "algorithm_graph") return false;
  const graph = state.algorithm.graph;
  if (!graph) return false;
  if (graph.nodes.some((node) => !isManagedFlowEditorNode(node))) return true;
  const entrypoints = graph.entrypoints ?? [];
  if (entrypoints.length > 1) return true;
  if (graph.nodes.filter((n) => n.kind === "trigger").length > 1) return true;
  const currentTrigger: BuilderGraphTrigger = graph.entryTrigger ?? "bar_close";
  if (
    entrypoints.length === 1 &&
    (entrypoints[0].trigger !== currentTrigger || entrypoints[0].id !== `trigger_${entrypoints[0].trigger}`)
  ) {
    return true;
  }
  return false;
}

/**
 * True when an `algorithm_graph` document contains hand-authored/external nodes,
 * multiple triggers/entrypoints, or diverges semantically (values/wiring) from what
 * the structured flow editor would emit. Visual stage edits must not silently
 * overwrite or pretend to edit such graphs.
 */
export function hasUnmergeableForeignGraph(state: BuilderState): boolean {
  if (state.algorithm?.builderMode !== "algorithm_graph") return false;
  if (hasStructuralForeignGraph(state)) return true;

  const graph = state.algorithm.graph;
  const currentTrigger: BuilderGraphTrigger = graph.entryTrigger ?? "bar_close";
  const overlayNodes = graph.nodes.filter(isOverlayNode);
  const rebuilt = buildExecutableFlowGraph(state, currentTrigger, overlayNodes);
  if (normalizeGraphForEquivalence(graph, state) === normalizeGraphForEquivalence(rebuilt, state)) {
    return false;
  }

  if (!detectFlowFeatures(state).requiresGraphMode && currentTrigger === "bar_close") {
    const conv = graphToStageBuilder(state);
    if (!conv.ok) return true;
    const stateSemantic = canonicalJson({
      indicators: state.indicators.map(normalizeIndicatorForEquivalence),
      entry: normalizeGroupForEquivalence(state.entry),
      trading: normalizeGroupForEquivalence(state.trading),
      exit: normalizeGroupForEquivalence(state.exit),
    });
    const convSemantic = canonicalJson({
      indicators: conv.indicators.map(normalizeIndicatorForEquivalence),
      entry: normalizeGroupForEquivalence(conv.entry),
      trading: normalizeGroupForEquivalence(conv.trading),
      exit: normalizeGroupForEquivalence(conv.exit),
    });
    return stateSemantic !== convSemantic;
  }

  return true;
}

export function detectFlowFeatures(state: BuilderState): FlowModeFeatures {
  const nodes = state.algorithm?.graph?.nodes ?? [];
  const stateUpdateNodes = nodes.filter(
    (node) => node.id.startsWith("state_write_") || (node.kind === "state" && node.data?.state_action !== undefined),
  );
  const expressionNodes = nodes.filter(
    (node) =>
      node.id.startsWith("expr_") ||
      (node.kind === "condition" && node.data?.mode === "expression" && !node.id.startsWith("else_cond_") && node.id !== "entry_position_gate"),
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

export function validateGraphIntegrity(graph: BuilderAlgorithmGraph): string[] {
  const nodeIds = new Set(graph.nodes.map((n) => n.id));
  const errors: string[] = [];
  for (const edge of graph.edges) {
    if (!nodeIds.has(edge.source)) {
      errors.push(`간선(${edge.id})의 출발 노드 '${edge.source}'가 존재하지 않습니다.`);
    }
    if (!nodeIds.has(edge.target)) {
      errors.push(`간선(${edge.id})의 도착 노드 '${edge.target}'가 존재하지 않습니다.`);
    }
  }
  return errors;
}

function activeNativeRiskRules(risk: BuilderState["risk"]): Array<"stop_loss" | "take_profit" | "trailing_stop" | "break_even" | "time_stop"> {
  const rules: Array<"stop_loss" | "take_profit" | "trailing_stop" | "break_even" | "time_stop"> = [];
  if (risk.stopLoss.enabled) rules.push("stop_loss");
  if (risk.takeProfit.enabled) rules.push("take_profit");
  // When activationProfitPct / bullPercent is set, `plan.risk.protection.trail` executes it
  // (matching core-engine-rust `model.rs`); avoid bypassing activation with a raw risk node.
  if (
    risk.trailingStop.enabled &&
    risk.trailingStop.basis !== "atr" &&
    risk.trailingStop.activationProfitPct == null &&
    risk.trailingStop.bullPercent == null
  ) {
    rules.push("trailing_stop");
  }
  if (risk.breakEven.enabled) rules.push("break_even");
  if ((risk.timeStop.maxBars ?? 0) >= 1 || (risk.timeStop.maxDays ?? 0) >= 1) {
    rules.push("time_stop");
  }
  return rules;
}

/**
 * Builds a complete, executable `algorithm_graph` directly from `state` and
 * flow-editor overlay nodes (`expr_*`, `else_cond_*`, `else_act_*`, `state_write_*`).
 * Guarantees:
 * - Matching `trigger_<entryTrigger>` node and `entrypoints`.
 * - NO `indicator -> condition` default edges (so `entry_position_gate`/`trading_window`
 *   cannot be bypassed by OR'd incoming edges in Rust `EvalSession::input_reached`).
 * - Active `risk_*` nodes wired `trading_window --(true)--> risk_* --(true)--> action_sell`.
 * - Sequential `ELSE IF` chaining on `false` branches (`wait` halts fall-through).
 * - Post-action `state_write_*` chains attached after `buy` / `sell` action nodes.
 */
function buildExecutableFlowGraph(
  state: BuilderState,
  trigger: BuilderGraphTrigger,
  overlayNodes: BuilderAlgorithmNode[],
): BuilderAlgorithmGraph {
  const nodes: BuilderAlgorithmNode[] = [];
  const edges: BuilderAlgorithmGraph["edges"] = [];
  const triggerId = `trigger_${trigger}`;
  const overlayById = new Map(overlayNodes.map((n) => [n.id, n]));

  nodes.push({
    id: triggerId,
    kind: "trigger",
    title: trigger === "bar_close" ? "Bar Close Trigger" : `${trigger} Trigger`,
    position: { x: 60, y: 250 },
    data: { mode: "trigger", trigger },
  });

  const indicatorMetadata = new Map<string, { series_target?: string; series_timeframe?: string }>();
  const indicatorAliases = new Set(state.indicators.map((ind) => ind.alias));
  const recordIndicatorMeta = (cond: BuilderCondition) => {
    const operands: Array<ConditionOperand | undefined> = [cond.left, cond.right, cond.low, cond.high];
    for (const op of operands) {
      if (op?.type !== "indicator" || !op.indicatorAlias || !indicatorAliases.has(op.indicatorAlias)) continue;
      const target = (op.seriesTarget ?? cond.candleScope?.seriesTarget)?.trim();
      const timeframe = (op.seriesTimeframe ?? cond.candleScope?.timeframe)?.trim();
      const prev = indicatorMetadata.get(op.indicatorAlias) ?? {};
      if (target && target !== "self" && !prev.series_target) prev.series_target = target;
      if (timeframe && timeframe !== "context" && !prev.series_timeframe) prev.series_timeframe = timeframe;
      if (prev.series_target || prev.series_timeframe) {
        indicatorMetadata.set(op.indicatorAlias, prev);
      }
    }
  };
  for (const group of [state.entry, state.trading, state.exit]) {
    if (group) walkConditionGroup(group, recordIndicatorMeta);
  }

  state.indicators.forEach((indicator, index) => {
    const id = `indicator_${indicator.alias}`;
    const meta = indicatorMetadata.get(indicator.alias);
    nodes.push({
      id,
      kind: "indicator",
      title: indicator.displayName || indicator.alias,
      position: { x: 280 + (index % 2) * 230, y: 40 + Math.floor(index / 2) * 150 },
      subtitle: `${indicator.indicatorId} · ${indicator.output}`,
      data: {
        mode: "indicator",
        alias: indicator.alias,
        indicator_id: canonicalIndicatorId(indicator.indicatorId),
        params: indicator.params,
        output: indicator.output,
        ...(indicator.benchmarkTarget !== undefined || ["beta", "alpha"].includes(indicator.indicatorId)
          ? { benchmark_target: indicator.benchmarkTarget ?? "auto" }
          : {}),
        ...(meta?.series_target ? { series_target: meta.series_target } : {}),
        ...(meta?.series_timeframe ? { series_timeframe: meta.series_timeframe } : {}),
      },
    });
    edges.push({
      id: `edge_${triggerId}_${indicator.alias}`,
      source: triggerId,
      target: id,
      branch: "default",
    });
  });

  const appendExecutableGroup = (
    stage: "entry" | "trading" | "exit",
    group: BuilderConditionGroup,
    nodeId: string,
    gateSource: string,
    position: { x: number; y: number },
    title: string,
    extraExprNodes: BuilderAlgorithmNode[],
    conditionIdPrefix: string = stage,
  ) => {
    const children = group.groups ?? [];
    const totalCount = group.conditions.length + children.length + extraExprNodes.length;
    nodes.push({
      id: nodeId,
      kind: "condition",
      title,
      position,
      subtitle: `${group.logic} · ${totalCount} conditions`,
      data: {
        mode: "logic_group",
        logic: group.logic,
        condition_count: totalCount,
        ...(group.negate !== undefined ? { negate: group.negate } : {}),
      },
    });
    const isEmptyGroup = totalCount === 0;
    if (isEmptyGroup) {
      edges.push({
        id: `edge_${gateSource}_${nodeId}`,
        source: gateSource,
        target: nodeId,
        branch: "true",
      });
    }

    group.conditions.forEach((condition, index) => {
      const rawCondNode = buildConditionNode(stage, condition, index);
      const condNode =
        conditionIdPrefix !== stage
          ? { ...rawCondNode, id: `${conditionIdPrefix}_condition_${condition.id}` }
          : rawCondNode;
      nodes.push(condNode);
      edges.push({
        id: `edge_${gateSource}_${condNode.id}`,
        source: gateSource,
        target: condNode.id,
        branch: "true",
      });
      edges.push({
        id: `edge_${condNode.id}_${nodeId}`,
        source: condNode.id,
        target: nodeId,
        branch: "default",
      });
    });

    extraExprNodes.forEach((exprNode) => {
      nodes.push(exprNode);
      edges.push({
        id: `edge_${gateSource}_${exprNode.id}`,
        source: gateSource,
        target: exprNode.id,
        branch: "true",
      });
      edges.push({
        id: `edge_${exprNode.id}_${nodeId}`,
        source: exprNode.id,
        target: nodeId,
        branch: "default",
      });
    });

    children.forEach((child, index) => {
      const childId = `${nodeId}_${index}`;
      appendExecutableGroup(
        stage,
        child,
        childId,
        gateSource,
        { x: position.x - 240, y: position.y + (index + 1) * 90 },
        `${title} / ${index + 1}`,
        [],
        conditionIdPrefix,
      );
      edges.push({
        id: `edge_${childId}_${nodeId}`,
        source: childId,
        target: nodeId,
        branch: "default",
      });
    });
  };

  const entryExprs = overlayNodes.filter((n) => n.id.startsWith("expr_entry_"));
  const exitExprs = overlayNodes.filter((n) => n.id.startsWith("expr_exit_"));
  const entryElses = overlayNodes.filter((n) => n.id.startsWith("else_cond_entry_"));
  const exitElses = overlayNodes.filter((n) => n.id.startsWith("else_cond_exit_"));
  const entryWrites = overlayNodes.filter((n) => n.id.startsWith("state_write_entry_"));
  const exitWrites = overlayNodes.filter((n) => n.id.startsWith("state_write_exit_"));

  const hasPrimaryEntry = hasAnyCondition(state.entry) || entryExprs.length > 0;
  const hasEntrySection = hasPrimaryEntry || entryElses.length > 0 || entryWrites.length > 0;
  const buyActionIds: string[] = [];

  if (hasEntrySection) {
    nodes.push({
      id: "entry_position_gate",
      kind: "condition",
      title: "Entry Position Gate",
      position: { x: 420, y: 120 },
      data: { mode: "expression", expression: 'state.position_state == "flat"' },
    });
    edges.push({
      id: `edge_${triggerId}_entry_gate`,
      source: triggerId,
      target: "entry_position_gate",
      branch: "default",
    });

    if (hasPrimaryEntry) {
      appendExecutableGroup(
        "entry",
        state.entry,
        STAGE_GROUP_NODE_IDS.entry,
        "entry_position_gate",
        { x: 760, y: 120 },
        "Entry Logic",
        entryExprs,
      );
      nodes.push({
        id: STAGE_ACTION_NODE_IDS.entry,
        kind: "action",
        title: "Buy Action",
        position: { x: 1080, y: 120 },
        data: { mode: "action", action: "buy" },
      });
      edges.push({
        id: `edge_${STAGE_GROUP_NODE_IDS.entry}_${STAGE_ACTION_NODE_IDS.entry}`,
        source: STAGE_GROUP_NODE_IDS.entry,
        target: STAGE_ACTION_NODE_IDS.entry,
        branch: "true",
      });
      buyActionIds.push(STAGE_ACTION_NODE_IDS.entry);
    }

    entryElses.forEach((condNode, idx) => {
      nodes.push(condNode);
      if (idx === 0) {
        edges.push({
          id: `edge_else_in_entry_${idx}`,
          source: hasPrimaryEntry ? STAGE_GROUP_NODE_IDS.entry : "entry_position_gate",
          target: condNode.id,
          branch: hasPrimaryEntry ? "false" : "true",
        });
      } else {
        edges.push({
          id: `edge_else_chain_entry_${idx}`,
          source: entryElses[idx - 1].id,
          target: condNode.id,
          branch: "false",
        });
      }
      const branchId = condNode.id.slice("else_cond_entry_".length);
      const actNode = overlayById.get(`else_act_entry_${branchId}`);
      if (actNode) {
        nodes.push(actNode);
        edges.push({
          id: `edge_else_act_entry_${branchId}`,
          source: condNode.id,
          target: actNode.id,
          branch: "true",
        });
        buyActionIds.push(actNode.id);
      }
    });

    if (entryWrites.length > 0 && buyActionIds.length === 0) {
      nodes.push({
        id: STAGE_ACTION_NODE_IDS.entry,
        kind: "action",
        title: "Buy Action",
        position: { x: 1080, y: 120 },
        data: { mode: "action", action: "buy" },
      });
      // Dormant loop edge keeps action_buy unreachable in Rust (no entry-less auto-fire)
      // while preserving state_write_entry_* until an entry condition is added.
      edges.push({
        id: `edge_entry_position_gate_${STAGE_ACTION_NODE_IDS.entry}_dormant`,
        source: "entry_position_gate",
        target: STAGE_ACTION_NODE_IDS.entry,
        branch: "loop",
      });
      buyActionIds.push(STAGE_ACTION_NODE_IDS.entry);
    }

    if (buyActionIds.length > 0 && entryWrites.length > 0) {
      entryWrites.forEach((w, idx) => {
        nodes.push(w);
        if (idx > 0) {
          edges.push({
            id: `edge_write_chain_entry_${idx}`,
            source: entryWrites[idx - 1].id,
            target: w.id,
            branch: "default",
          });
        }
      });
      buyActionIds.forEach((actId) => {
        edges.push({
          id: `edge_${actId}_write_entry_0`,
          source: actId,
          target: entryWrites[0].id,
          branch: "default",
        });
      });
    }
  }

  const tradingGroup = state.trading;
  const hasTrading = Boolean(tradingGroup && groupHasContent(tradingGroup));
  const hasPrimaryExit = hasAnyCondition(state.exit) || exitExprs.length > 0;
  const hasExitElses = exitElses.length > 0;
  const riskRules = activeNativeRiskRules(state.risk);
  const hasHoldingSection = hasTrading || hasPrimaryExit || hasExitElses || riskRules.length > 0 || exitWrites.length > 0;
  const sellActionIds: string[] = [];

  if (hasHoldingSection) {
    nodes.push({
      id: "trading_window",
      kind: "flow",
      title: "Trading Window",
      position: { x: 420, y: 420 },
      data: { flow: "trading_window" },
    });
    edges.push({
      id: `edge_${triggerId}_trading_window`,
      source: triggerId,
      target: "trading_window",
      branch: "default",
    });

    if (hasTrading && tradingGroup) {
      const commonConditions = tradingGroup.conditions.filter((c) => !hasActiveStageAction(c));
      const actionBuckets: Array<["scale_in" | "scale_out", BuilderCondition[]]> = [
        [
          "scale_in",
          tradingGroup.conditions.filter((c) => hasActiveStageAction(c) && c.stageAction.type === "scale_in"),
        ],
        [
          "scale_out",
          tradingGroup.conditions.filter((c) => hasActiveStageAction(c) && c.stageAction.type === "scale_out"),
        ],
      ];
      const activeBuckets = actionBuckets.filter(([, conds]) => conds.length > 0);
      if (activeBuckets.length === 0) {
        appendExecutableGroup(
          "trading",
          tradingGroup,
          STAGE_GROUP_NODE_IDS.trading,
          "trading_window",
          { x: 760, y: 310 },
          "Trading Logic",
          [],
        );
        nodes.push({
          id: STAGE_ACTION_NODE_IDS.trading,
          kind: "action",
          title: "Trading Action",
          position: { x: 1080, y: 310 },
          data: { mode: "action", action: "set_state" },
        });
        edges.push({
          id: `edge_${STAGE_GROUP_NODE_IDS.trading}_${STAGE_ACTION_NODE_IDS.trading}`,
          source: STAGE_GROUP_NODE_IDS.trading,
          target: STAGE_ACTION_NODE_IDS.trading,
          branch: "true",
        });
      } else {
        activeBuckets.forEach(([action, actionConds], bucketIdx) => {
          const actionGroup: BuilderConditionGroup = {
            logic: tradingGroup.logic,
            ...(tradingGroup.negate !== undefined ? { negate: tradingGroup.negate } : {}),
            conditions: [...commonConditions, ...actionConds],
            ...(tradingGroup.groups?.length ? { groups: tradingGroup.groups } : {}),
          };
          const groupId = `condition_trading_${action}_group`;
          const actionId = `action_${action}`;
          const posY = 270 + bucketIdx * 90;
          appendExecutableGroup(
            "trading",
            actionGroup,
            groupId,
            "trading_window",
            { x: 760, y: posY },
            `Trading ${action}`,
            [],
            `trading_${action}`,
          );
          nodes.push({
            id: actionId,
            kind: "action",
            title: action === "scale_in" ? "Scale In" : "Scale Out",
            position: { x: 1080, y: posY },
            data: stageActionNodeData(actionConds[0].stageAction!),
          });
          edges.push({
            id: `edge_${groupId}_${actionId}`,
            source: groupId,
            target: actionId,
            branch: "true",
          });
        });
      }
    }

    if (hasPrimaryExit || riskRules.length > 0) {
      nodes.push({
        id: STAGE_ACTION_NODE_IDS.exit,
        kind: "action",
        title: "Sell Action",
        position: { x: 1080, y: 480 },
        data: { mode: "action", action: "sell" },
      });
      sellActionIds.push(STAGE_ACTION_NODE_IDS.exit);
    }

    if (hasPrimaryExit) {
      appendExecutableGroup(
        "exit",
        state.exit,
        STAGE_GROUP_NODE_IDS.exit,
        "trading_window",
        { x: 760, y: 480 },
        "Exit Logic",
        exitExprs,
      );
      edges.push({
        id: `edge_${STAGE_GROUP_NODE_IDS.exit}_${STAGE_ACTION_NODE_IDS.exit}`,
        source: STAGE_GROUP_NODE_IDS.exit,
        target: STAGE_ACTION_NODE_IDS.exit,
        branch: "true",
      });
    }

    exitElses.forEach((condNode, idx) => {
      nodes.push(condNode);
      if (idx === 0) {
        edges.push({
          id: `edge_else_in_exit_${idx}`,
          source: hasPrimaryExit ? STAGE_GROUP_NODE_IDS.exit : "trading_window",
          target: condNode.id,
          branch: hasPrimaryExit ? "false" : "true",
        });
      } else {
        edges.push({
          id: `edge_else_chain_exit_${idx}`,
          source: exitElses[idx - 1].id,
          target: condNode.id,
          branch: "false",
        });
      }
      const branchId = condNode.id.slice("else_cond_exit_".length);
      const actNode = overlayById.get(`else_act_exit_${branchId}`);
      if (actNode) {
        nodes.push(actNode);
        edges.push({
          id: `edge_else_act_exit_${branchId}`,
          source: condNode.id,
          target: actNode.id,
          branch: "true",
        });
        sellActionIds.push(actNode.id);
      }
    });

    riskRules.forEach((rule, idx) => {
      const riskId = `risk_${rule}`;
      nodes.push({
        id: riskId,
        kind: "risk",
        title: `${rule} risk`,
        position: { x: 760, y: 600 + idx * 70 },
        data:
          rule === "time_stop" && (state.risk.timeStop.maxBars ?? 0) >= 1
            ? { rule, max_bars: state.risk.timeStop.maxBars }
            : { rule },
      });
      edges.push({
        id: `edge_trading_window_${riskId}`,
        source: "trading_window",
        target: riskId,
        branch: "true",
      });
      edges.push({
        id: `edge_${riskId}_action_sell`,
        source: riskId,
        target: STAGE_ACTION_NODE_IDS.exit,
        branch: "true",
      });
    });

    if (exitWrites.length > 0 && sellActionIds.length === 0) {
      nodes.push({
        id: STAGE_ACTION_NODE_IDS.exit,
        kind: "action",
        title: "Sell Action",
        position: { x: 1080, y: 480 },
        data: { mode: "action", action: "sell" },
      });
      // Dormant loop edge keeps action_sell unreachable in Rust (no entry-less auto-fire)
      // while preserving state_write_exit_* until an exit condition or risk rule is added.
      edges.push({
        id: `edge_trading_window_${STAGE_ACTION_NODE_IDS.exit}_dormant`,
        source: "trading_window",
        target: STAGE_ACTION_NODE_IDS.exit,
        branch: "loop",
      });
      sellActionIds.push(STAGE_ACTION_NODE_IDS.exit);
    }

    if (sellActionIds.length > 0 && exitWrites.length > 0) {
      exitWrites.forEach((w, idx) => {
        nodes.push(w);
        if (idx > 0) {
          edges.push({
            id: `edge_write_chain_exit_${idx}`,
            source: exitWrites[idx - 1].id,
            target: w.id,
            branch: "default",
          });
        }
      });
      sellActionIds.forEach((actId) => {
        edges.push({
          id: `edge_${actId}_write_exit_0`,
          source: actId,
          target: exitWrites[0].id,
          branch: "default",
        });
      });
    }
  }

  return {
    entryTrigger: trigger,
    entrypoints: [{ id: triggerId, trigger }],
    nodes,
    edges,
  };
}

/**
 * Automatically chooses `stage_builder` vs `algorithm_graph` based on actual
 * constructs used in the flow, preserving `ui.canvas` metadata.
 * Rebuilds the full executable graph on every edit for editor-owned strategies
 * so deleted conditions, risk protections, trigger changes, and sequential ELSE IF
 * chains stay 100% synchronized with Rust execution.
 */
export function syncBuilderModeAndGraph(state: BuilderState): BuilderState {
  const currentCanvas = state.algorithm.canvas;
  if (hasStructuralForeignGraph(state)) {
    return {
      ...state,
      algorithm: {
        ...state.algorithm,
        canvas: currentCanvas,
      },
    };
  }

  const features = detectFlowFeatures(state);
  const currentTrigger: BuilderGraphTrigger = state.algorithm.graph.entryTrigger ?? "bar_close";

  if (features.requiresGraphMode) {
    const overlayNodes = state.algorithm.graph.nodes.filter(isOverlayNode);
    const graph = buildExecutableFlowGraph(state, currentTrigger, overlayNodes);
    const integrityErrors = validateGraphIntegrity(graph);
    if (integrityErrors.length > 0) {
      throw new Error(integrityErrors[0]);
    }
    return {
      ...state,
      algorithm: {
        ...state.algorithm,
        builderMode: "algorithm_graph",
        canvas: currentCanvas,
        graph,
      },
    };
  }

  const baseGraph = deriveAlgorithmGraphFromLegacy({
    metadata: state.metadata,
    indicators: state.indicators,
    entry: state.entry,
    trading: state.trading,
    exit: state.exit,
    risk: state.risk,
  });

  return {
    ...state,
    algorithm: {
      ...state.algorithm,
      builderMode: "stage_builder",
      canvas: currentCanvas,
      graph: {
        ...baseGraph,
        entryTrigger: "bar_close",
        entrypoints: [{ id: "trigger_bar_close", trigger: "bar_close" }],
      },
    },
  };
}

export function setTriggerSelection(
  state: BuilderState,
  trigger: BuilderGraphTrigger,
): BuilderState {
  if (hasUnmergeableForeignGraph(state)) return state;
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
  if (hasUnmergeableForeignGraph(state)) return state;
  const cleanName = sanitizeStateVariableName(variableName);
  const nodeId = `state_write_${stage}_${cleanName}`;
  const nodes = [...state.algorithm.graph.nodes];
  const idx = nodes.findIndex((n) => n.id === nodeId);
  const node: BuilderAlgorithmNode = {
    id: nodeId,
    kind: "state",
    title: `${cleanName} = ${expression}`,
    position: { x: 1260, y: stage === "entry" ? 120 : 480 },
    data: {
      state_action: "write",
      variable: cleanName,
      write_mode: "overwrite",
      write_expression: expression,
    },
  };
  if (idx >= 0) nodes[idx] = node;
  else nodes.push(node);

  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: { ...state.algorithm.graph, nodes },
    },
  });
}

export function removeStateVariableWrite(state: BuilderState, nodeId: string): BuilderState {
  if (hasUnmergeableForeignGraph(state)) return state;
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
 * Stores ELSE IF overlay nodes (`else_cond_*` and optional `else_act_*`).
 * `syncBuilderModeAndGraph` wires them sequentially onto the `false` chain
 * of `condition_${stage}_group` (or directly after the stage gate when primary
 * conditions are empty).
 */
export function upsertElseIfBranch(
  state: BuilderState,
  stage: "entry" | "exit",
  branchId: string,
  expression: string,
  action: "buy" | "sell" | "wait",
): BuilderState {
  if (hasUnmergeableForeignGraph(state)) return state;
  const condExpr = expression.trim() || "true";
  const condNodeId = `else_cond_${stage}_${branchId}`;
  const actNodeId = `else_act_${stage}_${branchId}`;
  const nodes = state.algorithm.graph.nodes.filter((n) => n.id !== condNodeId && n.id !== actNodeId);

  nodes.push({
    id: condNodeId,
    kind: "condition",
    title:
      action === "wait"
        ? `아니면 대기: ${condExpr}`
        : `ELSE IF ${action === "buy" ? "매수" : "청산"}: ${condExpr}`,
    position: { x: 840, y: stage === "entry" ? 210 : 510 },
    data: {
      mode: "expression",
      expression: condExpr,
    },
  });

  if (action === "buy" || action === "sell") {
    nodes.push({
      id: actNodeId,
      kind: "action",
      title: action === "buy" ? "보조 매수" : "보조 청산",
      position: { x: 1120, y: stage === "entry" ? 210 : 510 },
      data: { mode: "action", action },
    });
  }

  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: { ...state.algorithm.graph, nodes },
    },
  });
}

export function removeElseIfBranch(state: BuilderState, condNodeId: string): BuilderState {
  if (hasUnmergeableForeignGraph(state)) return state;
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
  if (hasUnmergeableForeignGraph(state)) return state;
  const nodeId = `expr_${stage}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 5)}`;
  const node: BuilderAlgorithmNode = {
    id: nodeId,
    kind: "condition",
    title: title || expression,
    position: { x: 560, y: stage === "entry" ? 160 : 440 },
    data: { mode: "expression", expression },
  };
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      graph: {
        ...state.algorithm.graph,
        nodes: [...state.algorithm.graph.nodes, node],
      },
    },
  });
}

export function removeGraphNode(state: BuilderState, nodeId: string): BuilderState {
  if (hasUnmergeableForeignGraph(state)) return state;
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
  if (hasUnmergeableForeignGraph(state)) return state;
  const cleanName = sanitizeStateVariableName(rawName);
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

function escapeRegExp(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function conditionReferencesIndicator(cond: BuilderCondition, alias: string): boolean {
  const operands: Array<ConditionOperand | undefined> = [cond.left, cond.right, cond.low, cond.high];
  return (
    (cond.isCandlestick && cond.candlestickAlias === alias) ||
    operands.some((op) => op?.type === "indicator" && op.indicatorAlias === alias)
  );
}

function valueReferencesParam(value: unknown, paramName: string): boolean {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  return trimmed === `$${paramName}` || trimmed === `$params.${paramName}`;
}

function conditionReferencesParam(cond: BuilderCondition, paramName: string): boolean {
  const operands: Array<ConditionOperand | undefined> = [cond.left, cond.right, cond.low, cond.high];
  return (
    operands.some((op) => op?.type === "value" && valueReferencesParam(op.value, paramName)) ||
    valueReferencesParam(cond.lookbackBars, paramName) ||
    valueReferencesParam(cond.slopeBars, paramName) ||
    valueReferencesParam(cond.temporal?.bars, paramName) ||
    valueReferencesParam(cond.candleScope?.offsetBars, paramName)
  );
}

export function findIngredientUsages(
  state: BuilderState,
  kind: "indicator" | "param" | "state",
  identifier: string,
): string[] {
  const usages: string[] = [];
  const stageLabels: Record<"entry" | "trading" | "exit", string> = {
    entry: "진입 조건",
    trading: "분할매매 조건",
    exit: "청산 조건",
  };

  if (kind === "indicator") {
    const aliasRe = new RegExp(`(^|[^A-Za-z0-9_.$])${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
    (["entry", "trading", "exit"] as const).forEach((stage) => {
      walkConditionGroup(state[stage], (cond) => {
        if (conditionReferencesIndicator(cond, identifier)) {
          usages.push(`${stageLabels[stage]}: ${formatConditionSummary(cond, state.indicators, state.algorithm.runtimeParams)}`);
        }
      });
    });
    for (const ind of state.indicators) {
      if (ind.alias !== identifier && ind.params.source === identifier) {
        usages.push(`파생 지표: ${formatIndicatorChipLabel(ind)}`);
      }
    }
    for (const node of state.algorithm.graph.nodes) {
      if (!isOverlayNode(node)) continue;
      const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
      if (expr && aliasRe.test(expr)) usages.push(`확장 노드: ${node.title}`);
    }
  } else if (kind === "param") {
    const paramRe = new RegExp(`\\$(?:params\\.)?${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
    (["entry", "trading", "exit"] as const).forEach((stage) => {
      walkConditionGroup(state[stage], (cond) => {
        if (conditionReferencesParam(cond, identifier)) {
          usages.push(`${stageLabels[stage]}: ${formatConditionSummary(cond, state.indicators, state.algorithm.runtimeParams)}`);
        }
      });
    });
    for (const ind of state.indicators) {
      if (Object.values(ind.params).some((v) => valueReferencesParam(v, identifier))) {
        usages.push(`지표 설정: ${formatIndicatorChipLabel(ind)}`);
      }
    }
    for (const node of state.algorithm.graph.nodes) {
      if (!isOverlayNode(node)) continue;
      const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
      if (expr && paramRe.test(expr)) usages.push(`확장 노드: ${node.title}`);
    }
  } else {
    const stateRe = new RegExp(`state\\.${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
    for (const node of state.algorithm.graph.nodes) {
      if (!isOverlayNode(node)) continue;
      const isWrite = node.data?.variable === identifier && node.id.startsWith("state_write_");
      const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
      if (isWrite || (expr && stateRe.test(expr))) {
        usages.push(`확장 노드: ${node.title}`);
      }
    }
  }
  return usages;
}

export function removeIngredientWithUsages(
  state: BuilderState,
  kind: "indicator" | "param" | "state",
  identifier: string,
): BuilderState {
  if (hasStructuralForeignGraph(state)) return state;
  if (kind === "indicator") {
    const aliasRe = new RegExp(`(^|[^A-Za-z0-9_.$])${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
    const dropNodes = new Set(
      state.algorithm.graph.nodes
        .filter((node) => {
          if (!isOverlayNode(node)) return false;
          const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
          return Boolean(expr && aliasRe.test(expr));
        })
        .flatMap((node) =>
          node.id.startsWith("else_cond_")
            ? [node.id, `else_act_${node.id.slice("else_cond_".length)}`]
            : [node.id],
        ),
    );
    return syncBuilderModeAndGraph({
      ...state,
      indicators: state.indicators
        .filter((i) => i.alias !== identifier)
        .map((i) =>
          i.params.source === identifier
            ? { ...i, params: { ...i.params, source: "close" } }
            : i,
        ),
      entry: filterConditionsDeep(state.entry, (c) => !conditionReferencesIndicator(c, identifier)),
      exit: filterConditionsDeep(state.exit, (c) => !conditionReferencesIndicator(c, identifier)),
      trading: state.trading ? filterConditionsDeep(state.trading, (c) => !conditionReferencesIndicator(c, identifier)) : state.trading,
      algorithm: {
        ...state.algorithm,
        graph: {
          ...state.algorithm.graph,
          nodes: state.algorithm.graph.nodes.filter((n) => !dropNodes.has(n.id)),
          edges: state.algorithm.graph.edges.filter((e) => !dropNodes.has(e.source) && !dropNodes.has(e.target)),
        },
      },
    });
  }

  if (kind === "param") {
    const paramRe = new RegExp(`\\$(?:params\\.)?${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
    const dropNodes = new Set(
      state.algorithm.graph.nodes
        .filter((node) => {
          if (!isOverlayNode(node)) return false;
          const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
          return Boolean(expr && paramRe.test(expr));
        })
        .flatMap((node) =>
          node.id.startsWith("else_cond_")
            ? [node.id, `else_act_${node.id.slice("else_cond_".length)}`]
            : [node.id],
        ),
    );
    const paramObj = state.algorithm.runtimeParams.find((p) => p.name === identifier);
    const fallbackVal = paramObj?.defaultValue;
    return syncBuilderModeAndGraph({
      ...state,
      indicators: state.indicators.map((ind) => {
        const def = getIndicatorById(ind.indicatorId);
        const nextParams: Record<string, ParamValue> = {};
        for (const [k, v] of Object.entries(ind.params)) {
          if (valueReferencesParam(v, identifier)) {
            nextParams[k] = fallbackVal ?? def?.params.find((p) => p.name === k)?.default ?? 14;
          } else {
            nextParams[k] = v;
          }
        }
        return { ...ind, params: nextParams };
      }),
      entry: filterConditionsDeep(state.entry, (c) => !conditionReferencesParam(c, identifier)),
      exit: filterConditionsDeep(state.exit, (c) => !conditionReferencesParam(c, identifier)),
      trading: state.trading ? filterConditionsDeep(state.trading, (c) => !conditionReferencesParam(c, identifier)) : state.trading,
      algorithm: {
        ...state.algorithm,
        runtimeParams: state.algorithm.runtimeParams.filter((p) => p.name !== identifier),
        graph: {
          ...state.algorithm.graph,
          nodes: state.algorithm.graph.nodes.filter((n) => !dropNodes.has(n.id)),
          edges: state.algorithm.graph.edges.filter((e) => !dropNodes.has(e.source) && !dropNodes.has(e.target)),
        },
      },
    });
  }

  const stateRe = new RegExp(`state\\.${escapeRegExp(identifier)}([^A-Za-z0-9_]|$)`);
  const dropNodes = new Set(
    state.algorithm.graph.nodes
      .filter((node) => {
        if (!isOverlayNode(node)) return false;
        const isWrite = node.data?.variable === identifier && node.id.startsWith("state_write_");
        const expr = `${typeof node.data?.expression === "string" ? node.data.expression : ""} ${typeof node.data?.write_expression === "string" ? node.data.write_expression : ""}`.trim();
        return isWrite || Boolean(expr && stateRe.test(expr));
      })
      .flatMap((node) =>
        node.id.startsWith("else_cond_")
          ? [node.id, `else_act_${node.id.slice("else_cond_".length)}`]
          : [node.id],
      ),
  );
  return syncBuilderModeAndGraph({
    ...state,
    algorithm: {
      ...state.algorithm,
      stateVariables: state.algorithm.stateVariables.filter((v) => v.name !== identifier && v.id !== identifier),
      graph: {
        ...state.algorithm.graph,
        nodes: state.algorithm.graph.nodes.filter((n) => !dropNodes.has(n.id)),
        edges: state.algorithm.graph.edges.filter((e) => !dropNodes.has(e.source) && !dropNodes.has(e.target)),
      },
    },
  });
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
    ...(["beta", "alpha"].includes(def.id) ? { benchmarkTarget: "auto" as const } : {}),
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
  if (original === undefined) return after;
  if (same(before, after)) return original;
  if (Array.isArray(before) && Array.isArray(after)) {
    if (!Array.isArray(original)) return after;
    const identity = (v: unknown) => (isPlainObject(v) ? v.id ?? v.alias ?? v.name : undefined);
    return after.map((value, i) => {
      const id = identity(value);
      const oldIndex = id === undefined ? i : before.findIndex((v) => identity(v) === id);
      return oldIndex < 0 ? value : patchYamlTree(original[oldIndex], before[oldIndex], value);
    });
  }
  if (isPlainObject(before) && isPlainObject(after)) {
    if (!isPlainObject(original)) return after;
    const result: Record<string, unknown> = { ...original };
    for (const name of new Set([...Object.keys(before), ...Object.keys(after)])) {
      if (same(before[name], after[name]) && Object.prototype.hasOwnProperty.call(original, name)) {
        continue;
      }
      if (after[name] === undefined) delete result[name];
      else result[name] = patchYamlTree(result[name], before[name], after[name]);
    }
    return result;
  }
  return after;
}

function sanitizeYamlHhmmObject(obj: unknown, keys: readonly string[]): boolean {
  if (!isPlainObject(obj)) return false;
  let changed = false;
  for (const key of keys) {
    if (!Object.prototype.hasOwnProperty.call(obj, key)) continue;
    const raw = obj[key];
    if (typeof raw !== "string" && typeof raw !== "number") continue;
    const canon = canonicalizeHhmm(raw);
    if (canon === undefined) {
      delete obj[key];
      changed = true;
    } else if (canon !== raw) {
      obj[key] = canon;
      changed = true;
    }
  }
  return changed;
}

function sanitizeYamlHhmmFields(doc: unknown): boolean {
  if (!isPlainObject(doc)) return false;
  let changed = false;
  if (isPlainObject(doc.risk)) {
    if (sanitizeYamlHhmmObject(doc.risk.time_stop, ["force_exit_at_hhmm"])) changed = true;
    if (sanitizeYamlHhmmObject(doc.risk.entry_window, ["allow_entry_after_hhmm", "allow_entry_before_hhmm"])) {
      changed = true;
    }
  }
  if (isPlainObject(doc.watch_bot)) {
    if (
      sanitizeYamlHhmmObject(doc.watch_bot.time_window, [
        "allow_entry_after_hhmm",
        "allow_entry_before_hhmm",
        "force_exit_at_hhmm",
      ])
    ) {
      changed = true;
      if (isPlainObject(doc.watch_bot.time_window) && Object.keys(doc.watch_bot.time_window).length === 0) {
        delete doc.watch_bot.time_window;
      }
      if (Object.keys(doc.watch_bot).length === 0) {
        delete doc.watch_bot;
      }
    }
  }
  return changed;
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
  const unchanged = same(baseline, current);
  const loaded = yaml.load(originalSource);
  if (unchanged) {
    if (!sanitizeYamlHhmmFields(loaded)) return originalSource;
    return yaml.dump(loaded, { noRefs: true, lineWidth: -1 });
  }
  const patched = patchYamlTree(loaded, buildYamlStrategy(baseline), buildYamlStrategy(current));
  sanitizeYamlHhmmFields(patched);
  return yaml.dump(patched, { noRefs: true, lineWidth: -1 });
}

export function isIntegerIndicatorParam(p: {
  name: string;
  type: string;
  default: ParamValue;
  min?: number;
  step?: number;
  options?: unknown;
}): boolean {
  return (
    p.type === "number" &&
    !p.options &&
    typeof p.default === "number" &&
    Number.isInteger(p.default) &&
    Number.isInteger(p.min ?? 1) &&
    (p.step === undefined || Number.isInteger(p.step)) &&
    /(?:^|_)(?:period\d*|bars|lookback|span|tenkan|kijun|senkou_b|cycle|wma|roc\d*|fast|slow|signal|smooth_k|allow_overnight|hhmm)$/.test(
      p.name,
    )
  );
}

export function summarizeFlowIntent(state: BuilderState): string {
  const fmtNum = (v: number | null | undefined): string =>
    typeof v === "number" && Number.isFinite(v) ? String(v) : "?";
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
        ? `손절 ATR×${fmtNum(state.risk.stopLoss.atrMultiplier)}`
        : `손절 ${fmtNum(state.risk.stopLoss.percent)}%`,
    );
  }
  if (state.risk.trailingStop.enabled) {
    riskBits.push(
      state.risk.trailingStop.basis === "atr"
        ? `추적 ATR×${fmtNum(state.risk.trailingStop.atrMultiplier)}`
        : `추적 ${fmtNum(state.risk.trailingStop.percent)}%`,
    );
  }
  if (state.risk.takeProfit.enabled) {
    riskBits.push(
      state.risk.takeProfit.basis === "atr"
        ? `익절 ATR×${fmtNum(state.risk.takeProfit.atrMultiplier)}`
        : state.risk.takeProfit.basis === "r_multiple"
          ? `익절 ${fmtNum(state.risk.takeProfit.rMultiple)}R`
          : `익절 ${fmtNum(state.risk.takeProfit.percent)}%`,
    );
  }
  if (
    state.risk.timeStop.enabled &&
    typeof state.risk.timeStop.maxBars === "number" &&
    Number.isFinite(state.risk.timeStop.maxBars) &&
    state.risk.timeStop.maxBars >= 1
  ) {
    riskBits.push(`${state.risk.timeStop.maxBars}봉 청산`);
  }
  if (riskBits.length > 0) parts.push(`보호(${riskBits.join(", ")})`);

  if (parts.length === 1 && state.indicators.length > 0) {
    parts.push(`지표 ${state.indicators.map(formatIndicatorChipLabel).join(", ")}`);
  }
  return parts.join(" · ");
}
