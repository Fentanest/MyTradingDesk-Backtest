import { resolveParamRef } from "./resolveParamRef";
import {
  OPERATOR_LABELS,
  type BuilderAlgorithmCanvasState,
  type BuilderAlgorithmGraph,
  type BuilderAlgorithmNode,
  type BuilderAlgorithmNodeKind,
  type BuilderAlgorithmState,
  type BuilderCondition,
  type BuilderConditionGroup,
  type BuilderIndicator,
  type BuilderMetadata,
  type RiskManagement,
} from "./builder-types";
import { normalizeGraphEntrypoints } from "./runtimeSupport";
import { CANDLESTICK_PATTERNS } from "./constants";

const CANDLESTICK_IDS = new Set(CANDLESTICK_PATTERNS.map((pattern) => pattern.id));

export interface AlgorithmLegacySeed {
  metadata: BuilderMetadata;
  indicators: BuilderIndicator[];
  entry: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  risk: RiskManagement;
}

type StrategyStage = "entry" | "trading" | "exit";

const PRICE_FIELD_LABELS: Record<NonNullable<BuilderCondition["left"]["priceField"]>, string> = {
  close: "close",
  open: "open",
  high: "high",
  low: "low",
  price: "price",
  volume: "volume",
};

export const DEFAULT_ALGORITHM_CANVAS: BuilderAlgorithmCanvasState = {
  x: 0,
  y: 0,
  zoom: 0.92,
};

function makeNode(
  id: string,
  kind: BuilderAlgorithmNodeKind,
  title: string,
  position: { x: number; y: number },
  subtitle?: string,
  data?: BuilderAlgorithmNode["data"],
): BuilderAlgorithmNode {
  return {
    id,
    kind,
    title,
    subtitle,
    position,
    data,
  };
}

function buildRiskSummary(risk: RiskManagement): string {
  const enabled: string[] = [];
  if (risk.stopLoss.enabled) {
    // 진입가 기준 5% 와 자본 기준 5% 는 전혀 다른 규칙 — 요약에서 구분한다.
    const basisLabel = risk.stopLoss.basis === "equity_pct" ? "(자본)" : "";
    enabled.push(`손절 ${risk.stopLoss.percent}%${basisLabel}`);
  }
  if (risk.takeProfit.enabled) enabled.push(`익절 ${risk.takeProfit.percent}%`);
  if (risk.trailingStop.enabled) enabled.push(`트레일 ${risk.trailingStop.percent}%`);
  if (risk.breakEven.enabled) enabled.push(`본전이동 ${risk.breakEven.percent}%`);
  if (risk.entryWindow.enabled) enabled.push("진입 시간 제한");
  if (risk.timeStop.enabled) enabled.push(`강제 청산 ${risk.timeStop.forceExitAtHhmm}`);
  if (risk.profitProtect.enabled) enabled.push(`수익 보호 ${risk.profitProtect.activationProfitPct}%→${risk.profitProtect.protectProfitPct}%`);
  if (risk.regimeGuard.enabled) enabled.push("강세장 판정");
  if (risk.maxDailyBuysPerSymbol !== null) enabled.push(`종목별 하루 매수 ${risk.maxDailyBuysPerSymbol}회`);
  return enabled.length > 0 ? enabled.join(" · ") : "활성 리스크 규칙 없음";
}

function groupHasContent(group: BuilderConditionGroup | undefined): boolean {
  return !!group && (group.conditions.length > 0 || (group.groups ?? []).some(groupHasContent));
}

function hasLegacyExecutionContent(seed: AlgorithmLegacySeed): boolean {
  return (
    seed.indicators.length > 0 ||
    groupHasContent(seed.entry) ||
    groupHasContent(seed.trading) ||
    groupHasContent(seed.exit) ||
    seed.risk.stopLoss.enabled ||
    seed.risk.takeProfit.enabled ||
    seed.risk.trailingStop.enabled ||
    seed.risk.breakEven.enabled ||
    seed.risk.timeStop.enabled ||
    seed.risk.entryWindow.enabled ||
    seed.risk.profitProtect.enabled ||
    seed.risk.regimeGuard.enabled ||
    seed.risk.maxDailyBuysPerSymbol !== null
  );
}

function isFinitePosition(position: BuilderAlgorithmNode["position"] | undefined): position is BuilderAlgorithmNode["position"] {
  if (!position) {
    return false;
  }
  return Number.isFinite(position.x) && Number.isFinite(position.y);
}

function shouldHydrateGraphFromLegacy(
  seed: AlgorithmLegacySeed,
  graph: Partial<BuilderAlgorithmGraph> | undefined,
): boolean {
  if (!graph || !Array.isArray(graph.nodes) || !Array.isArray(graph.edges)) {
    return true;
  }

  const hasLegacyContent = hasLegacyExecutionContent(seed);
  return hasLegacyContent && graph.nodes.length === 0;
}

function normalizeGraphNodes(
  graph: BuilderAlgorithmGraph,
  fallbackGraph: BuilderAlgorithmGraph,
): BuilderAlgorithmGraph {
  const fallbackPositions = new Map(
    fallbackGraph.nodes.map((node) => [node.id, node.position] as const),
  );

  return {
    entryTrigger: graph.entryTrigger || fallbackGraph.entryTrigger,
    entrypoints: normalizeGraphEntrypoints({
      entryTrigger: graph.entryTrigger || fallbackGraph.entryTrigger,
      entrypoints: graph.entrypoints || fallbackGraph.entrypoints,
      nodes: graph.nodes,
    }),
    nodes: graph.nodes.map((node, index) => ({
      ...node,
      position:
        isFinitePosition(node.position)
          ? node.position
          : fallbackPositions.get(node.id) || {
              x: 120 + (index % 4) * 240,
              y: 120 + Math.floor(index / 4) * 140,
            },
    })),
    edges: graph.edges,
  };
}

function hasStageConditionNodes(
  graph: BuilderAlgorithmGraph,
  stage: StrategyStage,
): boolean {
  return graph.nodes.some((node) => {
    if (node.kind !== "condition" || !node.data) {
      return false;
    }
    return node.data.mode !== "logic_group" && node.id.startsWith(`${stage}_condition_`);
  });
}

function hasRiskNode(graph: BuilderAlgorithmGraph): boolean {
  return graph.nodes.some((node) => node.kind === "risk");
}

function findIndicatorNodeIdByAlias(graph: BuilderAlgorithmGraph, alias: string): string | undefined {
  const indicatorNode = graph.nodes.find(
    (node) => node.kind === "indicator" && node.data?.alias === alias,
  );
  return indicatorNode?.id;
}

function summarizeOperand(condition: BuilderCondition["left"] | BuilderCondition["right"]): string {
  if (condition.type === "indicator") {
    return condition.indicatorOutput
      ? `${condition.indicatorAlias}.${condition.indicatorOutput}`
      : (condition.indicatorAlias || "indicator");
  }

  if (condition.type === "price") {
    const base = condition.priceField ? PRICE_FIELD_LABELS[condition.priceField] : "price";
    if (
      (condition.seriesTarget && condition.seriesTarget !== "self") ||
      (condition.seriesTimeframe && condition.seriesTimeframe !== "context")
    ) {
      return `${condition.seriesTarget || "self"}.${condition.seriesTimeframe || "context"}.${base}`;
    }
    return base;
  }

  if (condition.type === "fundamental") return `fund.${condition.fundamentalField || "per"}`;
  if (condition.type === "session") return `session.${condition.sessionField || "high"}`;
  if (condition.type === "event") return `event.${condition.eventField || "side"}`;
  if (condition.type === "calendar") return condition.calendarField || "weekday";

  return String(condition.value ?? 0);
}

function summarizeCondition(condition: BuilderCondition): { title: string; subtitle: string } {
  if (condition.isCandlestick && condition.candlestickAlias) {
    return {
      title: `${condition.candlestickAlias} ${condition.candlestickSignal || "detected"}`,
      subtitle: "candlestick condition",
    };
  }

  const left = summarizeOperand(condition.left);
  const right = condition.operator === "between" && condition.low && condition.high
    ? `${summarizeOperand(condition.low)} ~ ${summarizeOperand(condition.high)}`
    : condition.operator === "rising" || condition.operator === "falling"
      ? `${condition.lookbackBars ?? ""}봉`
      : summarizeOperand(condition.right);
  return {
    title: `${condition.negate ? "NOT " : ""}${left} ${OPERATOR_LABELS[condition.operator]} ${right}`,
    subtitle: "operand condition",
  };
}

function conditionNodePosition(stage: StrategyStage, index: number): { x: number; y: number } {
  const baseY = stage === "entry" ? 40 : stage === "trading" ? 220 : 400;
  return {
    x: 560,
    y: baseY + index * 110,
  };
}

function conditionGroupPosition(stage: StrategyStage): { x: number; y: number } {
  if (stage === "entry") {
    return { x: 840, y: 120 };
  }
  if (stage === "trading") {
    return { x: 840, y: 280 };
  }
  return { x: 840, y: 470 };
}

function actionPosition(stage: StrategyStage): { x: number; y: number } {
  if (stage === "entry") {
    return { x: 1120, y: 120 };
  }
  if (stage === "trading") {
    return { x: 1120, y: 280 };
  }
  return { x: 1120, y: 470 };
}

function buildConditionNode(
  stage: StrategyStage,
  condition: BuilderCondition,
  index: number,
): BuilderAlgorithmNode {
  const summary = summarizeCondition(condition);

  return makeNode(
    `${stage}_condition_${condition.id}`,
    "condition",
    summary.title,
    conditionNodePosition(stage, index),
    summary.subtitle,
    condition.isCandlestick
      ? {
          mode: "condition",
          left_type: "indicator",
          left_indicator_alias: condition.candlestickAlias,
          left_output: "value",
          ...conditionExtraData(condition),
          operator: condition.candlestickSignal === "bullish" ? "greater_than"
            : condition.candlestickSignal === "bearish" ? "less_than" : "not_equal",
          right_type: "value",
          right_value: 0,
          ...(condition.candleScope ? {
            series_target: condition.candleScope.seriesTarget,
            series_timeframe: condition.candleScope.timeframe,
            candle_reference: condition.candleScope.reference,
            candle_offset_bars: resolveParamRef("strategy.entry.conditions[].candle_offset_bars", condition.candleScope.offsetBars, [], { candleReference: condition.candleScope.reference }).preserveOffset ? condition.candleScope.offsetBars : undefined,
          } : {}),
        }
      : {
          mode: "condition",
          left_type: condition.left.type,
          left_indicator_alias: condition.left.indicatorAlias,
        left_output: condition.left.indicatorOutput,
        left_price_field: condition.left.priceField,
        left_fundamental_field: condition.left.fundamentalField,
        left_session_field: condition.left.sessionField,
        left_event_field: condition.left.eventField,
        left_series_target: condition.left.seriesTarget,
        left_series_timeframe: condition.left.seriesTimeframe,
        left_value: condition.left.value,
        operator: condition.operator,
        compare_scalar: condition.compareScalar,
        compare_operation: condition.compareOperation,
        right_type: condition.right.type,
        right_indicator_alias: condition.right.indicatorAlias,
        right_output: condition.right.indicatorOutput,
        right_price_field: condition.right.priceField,
        right_fundamental_field: condition.right.fundamentalField,
        right_session_field: condition.right.sessionField,
        right_event_field: condition.right.eventField,
        right_series_target: condition.right.seriesTarget,
        right_series_timeframe: condition.right.seriesTimeframe,
        right_value: condition.right.value,
        ...operandCalendarData("left", condition.left),
        ...operandCalendarData("right", condition.right),
        ...(condition.operator === "between" ? { ...operandNodeData("low", condition.low), ...operandNodeData("high", condition.high) } : {}),
        ...conditionExtraData(condition),
      },
  );
}

function conditionExtraData(condition: BuilderCondition): Record<string, unknown> {
  return {
    ...(condition.negate !== undefined ? { negate: condition.negate } : {}),
    ...(condition.temporal ? { temporal_kind: condition.temporal.kind, temporal_bars: condition.temporal.bars } : {}),
    ...(condition.lookbackBars !== undefined ? { lookback_bars: condition.lookbackBars } : {}),
    ...(condition.slopeBars !== undefined ? { slope_bars: condition.slopeBars } : {}),
  };
}

function operandCalendarData(prefix: "left" | "right", operand: BuilderCondition["left"]): Record<string, unknown> {
  return operand.type === "calendar" ? { [`${prefix}_calendar_field`]: operand.calendarField || "weekday" } : {};
}

// between 양끝(low, high)을 left/right 와 같은 접미사의 노드 데이터로 옮긴다.
function operandNodeData(prefix: "low" | "high", operand: BuilderCondition["left"] | undefined): Record<string, unknown> {
  if (!operand) return {};
  return {
    [`${prefix}_type`]: operand.type,
    [`${prefix}_indicator_alias`]: operand.indicatorAlias,
    [`${prefix}_output`]: operand.indicatorOutput,
    [`${prefix}_price_field`]: operand.priceField,
    [`${prefix}_fundamental_field`]: operand.fundamentalField,
    [`${prefix}_session_field`]: operand.sessionField,
    [`${prefix}_event_field`]: operand.eventField,
    [`${prefix}_series_target`]: operand.seriesTarget,
    [`${prefix}_series_timeframe`]: operand.seriesTimeframe,
    [`${prefix}_value`]: operand.value,
    ...(operand.type === "calendar" ? { [`${prefix}_calendar_field`]: operand.calendarField || "weekday" } : {}),
  };
}

function collectReferencedIndicatorAliases(condition: BuilderCondition): string[] {
  const aliases = new Set<string>();

  if (condition.left.type === "indicator" && condition.left.indicatorAlias) {
    aliases.add(condition.left.indicatorAlias);
  }

  if (condition.right.type === "indicator" && condition.right.indicatorAlias) {
    aliases.add(condition.right.indicatorAlias);
  }

  for (const bound of [condition.low, condition.high]) {
    if (bound?.type === "indicator" && bound.indicatorAlias) aliases.add(bound.indicatorAlias);
  }

  if (condition.isCandlestick && condition.candlestickAlias) {
    aliases.add(condition.candlestickAlias);
  }

  return [...aliases];
}

function appendConditionStage(
  stage: StrategyStage,
  group: BuilderConditionGroup,
  nodes: BuilderAlgorithmNode[],
  edges: BuilderAlgorithmGraph["edges"],
): void {
  const groupNodeId =
    stage === "entry"
      ? "condition_entry_group"
      : stage === "trading"
        ? "condition_trading_group"
        : "condition_exit_group";
  const actionNodeId =
    stage === "entry" ? "action_buy" : stage === "trading" ? "action_manage" : "action_sell";
  const ruleLabel = stage === "entry" ? "entry rule" : stage === "trading" ? "trading rule" : "exit rule";

  const appendGroup = (current: BuilderConditionGroup, nodeId: string, parentNodeId: string | undefined, position: { x: number; y: number }, title: string) => {
    const children = current.groups ?? [];
    nodes.push(
      makeNode(
        nodeId,
        "condition",
        title,
        position,
        `${current.logic} · ${current.conditions.length + children.length} conditions`,
        {
          mode: "logic_group",
          logic: current.logic,
          condition_count: current.conditions.length + children.length,
          ...(current.negate !== undefined ? { negate: current.negate } : {}),
        },
      ),
    );
    if (parentNodeId) {
      edges.push({ id: `edge_${nodeId}_${parentNodeId}`, source: nodeId, target: parentNodeId, label: ruleLabel, branch: "default" });
    }

    current.conditions.forEach((condition, index) => {
      const conditionNode = buildConditionNode(stage, condition, index);
      nodes.push(conditionNode);
      edges.push({
        id: `edge_${conditionNode.id}_${nodeId}`,
        source: conditionNode.id,
        target: nodeId,
        label: ruleLabel,
        branch: "default",
      });

      collectReferencedIndicatorAliases(condition).forEach((alias) => {
        edges.push({
          id: `edge_indicator_${alias}_${conditionNode.id}`,
          source: `indicator_${alias}`,
          target: conditionNode.id,
          label: "signal",
          branch: "default",
        });
      });
    });

    children.forEach((child, index) => {
      const childPosition = { x: position.x - 280, y: position.y + (index + 1) * 90 };
      appendGroup(child, `${nodeId}_${index}`, nodeId, childPosition, `${title} / ${index + 1}`);
    });
  };

  appendGroup(
    group, groupNodeId, undefined, conditionGroupPosition(stage),
    stage === "entry" ? "Entry Logic" : stage === "trading" ? "Trading Logic" : "Exit Logic",
  );

  edges.push({
    id: `edge_${groupNodeId}_${actionNodeId}`,
    source: groupNodeId,
    target: actionNodeId,
    label: stage === "trading" ? "monitor" : "true",
    branch: "true",
  });
}

function mergeMissingLegacyStages(
  seed: AlgorithmLegacySeed,
  graph: BuilderAlgorithmGraph,
): BuilderAlgorithmGraph {
  const nextNodes = [...graph.nodes];
  const nextEdges = [...graph.edges];
  const existingNodeIds = new Set(nextNodes.map((node) => node.id));
  const existingEdgeIds = new Set(nextEdges.map((edge) => edge.id));

  const appendStageIfMissing = (stage: StrategyStage, group: BuilderConditionGroup | undefined) => {
    if (!group || !groupHasContent(group) || hasStageConditionNodes(graph, stage)) {
      return;
    }

    const stageNodes: BuilderAlgorithmNode[] = [];
    const stageEdges: BuilderAlgorithmGraph["edges"] = [];
    appendConditionStage(stage, group, stageNodes, stageEdges);

    for (const node of stageNodes) {
      if (!existingNodeIds.has(node.id)) {
        nextNodes.push(node);
        existingNodeIds.add(node.id);
      }
    }

    for (const edge of stageEdges) {
      let rewrittenEdge = edge;
      if (edge.source.startsWith("indicator_") && !existingNodeIds.has(edge.source)) {
        const alias = edge.source.replace(/^indicator_/, "");
        const sourceNodeId = findIndicatorNodeIdByAlias(graph, alias);
        if (sourceNodeId) {
          rewrittenEdge = {
            ...edge,
            source: sourceNodeId,
            id: `${sourceNodeId}_${edge.target}_${edge.label || "signal"}`,
          };
        }
      }
      if (!existingEdgeIds.has(rewrittenEdge.id)) {
        nextEdges.push(rewrittenEdge);
        existingEdgeIds.add(rewrittenEdge.id);
      }
    }
  };

  appendStageIfMissing("entry", seed.entry);
  appendStageIfMissing("trading", seed.trading);
  appendStageIfMissing("exit", seed.exit);

  if (!hasRiskNode(graph) && buildRiskSummary(seed.risk) !== "활성 리스크 규칙 없음") {
    const riskNode = makeNode(
      "risk_rules",
      "risk",
      "Risk Rules",
      { x: 1360, y: 390 },
      buildRiskSummary(seed.risk),
      // The risk summary belongs in subtitle; runtime reads the top-level risk.
      {},
    );
    if (!existingNodeIds.has(riskNode.id)) {
      nextNodes.push(riskNode);
    }
  }

  return {
    ...graph,
    nodes: nextNodes,
    edges: nextEdges,
  };
}

export function deriveAlgorithmGraphFromLegacy(seed: AlgorithmLegacySeed): BuilderAlgorithmGraph {
  const nodes: BuilderAlgorithmNode[] = [];
  const edges: BuilderAlgorithmGraph["edges"] = [];

  nodes.push(
    makeNode(
      "trigger_bar_close",
      "trigger",
      "Bar Close Trigger",
      { x: 60, y: 250 },
      "전략 평가 시작점",
      { mode: "trigger", trigger: "bar_close" },
    ),
  );

  seed.indicators.forEach((indicator, index) => {
    const x = 280 + (index % 2) * 230;
    const y = 40 + Math.floor(index / 2) * 150;
    nodes.push(
      makeNode(
        `indicator_${indicator.alias}`,
        "indicator",
        indicator.displayName || indicator.alias,
        { x, y },
        `${indicator.indicatorId} · ${indicator.output}`,
        {
          mode: "indicator",
          alias: indicator.alias,
          indicator_id: CANDLESTICK_IDS.has(indicator.indicatorId)
            ? `candle_${indicator.indicatorId}` : indicator.indicatorId,
          params: indicator.params,
          output: indicator.output,
          benchmark_target: indicator.benchmarkTarget,
        },
      ),
    );
    edges.push({
      id: `edge_trigger_${indicator.alias}`,
      source: "trigger_bar_close",
      target: `indicator_${indicator.alias}`,
      label: "calc",
      branch: "default",
    });
  });

  appendConditionStage("entry", seed.entry, nodes, edges);
  if (seed.trading && groupHasContent(seed.trading)) {
    appendConditionStage("trading", seed.trading, nodes, edges);
  }
  appendConditionStage("exit", seed.exit, nodes, edges);

  nodes.push(
    makeNode(
      "action_buy",
      "action",
      "Buy Action",
      actionPosition("entry"),
      "진입 주문 실행",
      { mode: "action", action: "buy" },
    ),
    makeNode(
      "action_manage",
      "action",
      "Trading Action",
      actionPosition("trading"),
      "보유 중 조건과 재진입 루프 관리",
      { mode: "action", action: "set_state" },
    ),
    makeNode(
      "state_position",
      "state",
      "Position State",
      { x: 1360, y: 220 },
      "보유 중 상태와 매매 구간 추적",
      { state: "in_position", variable: "position_state" },
    ),
    makeNode(
      "action_sell",
      "action",
      "Sell Action",
      actionPosition("exit"),
      "청산 주문 실행",
      { mode: "action", action: "sell" },
    ),
    makeNode(
      "risk_rules",
      "risk",
      "Risk Rules",
      { x: 1360, y: 390 },
      buildRiskSummary(seed.risk),
      // The risk summary belongs in subtitle; runtime reads the top-level risk.
      {},
    ),
  );

  edges.push(
    { id: "edge_buy_state", source: "action_buy", target: "state_position", label: "entered", branch: "default" },
    ...(seed.trading && groupHasContent(seed.trading)
      ? [
          { id: "edge_state_trading", source: "state_position", target: "condition_trading_group", label: "trading", branch: "loop" as const },
          { id: "edge_trading_state", source: "action_manage", target: "state_position", label: "keep managing", branch: "loop" as const },
        ]
      : [{ id: "edge_state_exit", source: "state_position", target: "condition_exit_group", label: "monitor", branch: "loop" as const }]),
    ...(seed.trading && groupHasContent(seed.trading)
      ? [{ id: "edge_state_exit_after_trading", source: "state_position", target: "condition_exit_group", label: "exit watch", branch: "default" as const }]
      : []),
    { id: "edge_sell_risk", source: "action_sell", target: "risk_rules", label: "post-trade", branch: "default" },
  );

  return {
    entryTrigger: "bar_close",
    entrypoints: [{ id: "trigger_bar_close", trigger: "bar_close" }],
    nodes,
    edges,
  };
}

export function createInitialAlgorithmState(seed: AlgorithmLegacySeed): BuilderAlgorithmState {
  return {
    builderMode: "stage_builder",
    paramGroups: [],
    runtimeParams: [],
    stateVariables: [
      {
        id: "highest_since_entry",
        name: "highest_since_entry",
        valueType: "number",
        initialValue: null,
        scope: "per_symbol",
      },
      {
        id: "last_exit_price",
        name: "last_exit_price",
        valueType: "number",
        initialValue: null,
        scope: "per_symbol",
      },
      {
        id: "position_state",
        name: "position_state",
        valueType: "string",
        initialValue: "flat",
        scope: "per_symbol",
      },
    ],
    graph: deriveAlgorithmGraphFromLegacy(seed),
    canvas: DEFAULT_ALGORITHM_CANVAS,
  };
}

export function ensureAlgorithmState(
  seed: AlgorithmLegacySeed,
  algorithm?: Partial<BuilderAlgorithmState> | null,
): BuilderAlgorithmState {
  const fallback = createInitialAlgorithmState(seed);
  const shouldHydrateGraph = shouldHydrateGraphFromLegacy(seed, algorithm?.graph);
  const normalizedGraph =
    algorithm?.graph && Array.isArray(algorithm.graph.nodes) && Array.isArray(algorithm.graph.edges)
      ? normalizeGraphNodes(
          {
            entryTrigger: algorithm.graph.entryTrigger || fallback.graph.entryTrigger,
            entrypoints: algorithm.graph.entrypoints || fallback.graph.entrypoints,
            nodes: algorithm.graph.nodes,
            edges: algorithm.graph.edges,
          },
          fallback.graph,
        )
      : fallback.graph;
  const mergedGraph = shouldHydrateGraph ? fallback.graph : mergeMissingLegacyStages(seed, normalizedGraph);

  return {
    builderMode: algorithm?.builderMode ?? fallback.builderMode,
    paramGroups: algorithm?.paramGroups ?? fallback.paramGroups,
    runtimeParams: algorithm?.runtimeParams ?? fallback.runtimeParams,
    stateVariables: algorithm?.stateVariables ?? fallback.stateVariables,
    graph: mergedGraph,
    canvas: {
      x: shouldHydrateGraph ? fallback.canvas.x : (algorithm?.canvas?.x ?? fallback.canvas.x),
      y: shouldHydrateGraph ? fallback.canvas.y : (algorithm?.canvas?.y ?? fallback.canvas.y),
      zoom: shouldHydrateGraph ? fallback.canvas.zoom : (algorithm?.canvas?.zoom ?? fallback.canvas.zoom),
    },
  };
}
