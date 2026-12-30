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
  type BuilderStageAction,
  type BuilderState,
  type ConditionOperand,
  type RiskManagement,
} from "./builder-types";
import { normalizeGraphEntrypoints } from "./runtimeSupport";
import { CANDLESTICK_IDS } from "./constants";
import { conditionExtraData } from "./condition-metadata";
import { groupHasContent } from "./condition-group";
import { operator_normalization } from "./yamlNormalization";

export interface AlgorithmLegacySeed {
  metadata: BuilderMetadata;
  indicators: BuilderIndicator[];
  entry: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  risk: RiskManagement;
}

type StrategyStage = "entry" | "trading" | "exit";

const ALGORITHM_PRICE_FIELD_LABELS: Record<NonNullable<BuilderCondition["left"]["priceField"]>, string> = {
  close: "close",
  open: "open",
  high: "high",
  low: "low",
  price: "price",
  volume: "volume",
};

export const STAGE_GROUP_NODE_IDS: Record<StrategyStage, string> = {
  entry: "condition_entry_group",
  trading: "condition_trading_group",
  exit: "condition_exit_group",
};

export const STAGE_ACTION_NODE_IDS: Record<StrategyStage, string> = {
  entry: "action_buy",
  trading: "action_manage",
  exit: "action_sell",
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
  if (risk.reentryCooldown?.enabled) enabled.push(`재진입 대기 ${risk.reentryCooldown.bars}봉`);
  if (risk.maxScaleInCount != null) enabled.push(`추가매수 ${risk.maxScaleInCount}회 한도`);
  return enabled.length > 0 ? enabled.join(" · ") : "활성 리스크 규칙 없음";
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
    seed.risk.maxDailyBuysPerSymbol !== null ||
    seed.risk.reentryCooldown?.enabled === true ||
    seed.risk.maxScaleInCount != null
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
    const base = condition.priceField ? ALGORITHM_PRICE_FIELD_LABELS[condition.priceField] : "price";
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

function conditionScopeData(condition: BuilderCondition): Record<string, unknown> {
  const scope = condition.candleScope;
  if (!scope) return {};
  const preserveOffset = resolveParamRef(
    "strategy.entry.conditions[].candle_offset_bars",
    scope.offsetBars,
    [],
    { candleReference: scope.reference },
  ).preserveOffset;
  return {
    series_target: scope.seriesTarget,
    series_timeframe: scope.timeframe,
    candle_reference: scope.reference,
    ...(preserveOffset ? { candle_offset_bars: scope.offsetBars } : {}),
  };
}

export function stageActionNodeData(action: BuilderStageAction): Record<string, unknown> {
  const hasValidSizingValue =
    (typeof action.value === "number" && Number.isFinite(action.value)) ||
    (typeof action.value === "string" && action.value.trim() !== "");
  const data: Record<string, unknown> = {
    mode: "action",
    action: action.type,
    sizing_basis: action.sizingBasis,
    ...(hasValidSizingValue ? { sizing_value: action.value } : {}),
  };
  if (typeof action.value === "number" && Number.isFinite(action.value) && action.value > 0) {
    if (action.sizingBasis === "fixed_quantity") {
      data.size_mode = "quantity";
      data.size_value = Math.max(1, Math.round(action.value));
    } else if (action.sizingBasis === "entry_quantity_pct") {
      data.size_mode = "fraction";
      data.size_value = action.value / 100;
    } else if (action.sizingBasis === "holding_quantity_pct") {
      data.size_mode = "holding_fraction";
      data.size_value = action.value / 100;
    }
  }
  return data;
}

export function hasActiveStageAction(condition: BuilderCondition): condition is BuilderCondition & { stageAction: BuilderStageAction } {
  return !!condition.stageAction && condition.stageAction.type !== "none";
}

function operandDataFields(
  prefix: "left" | "right" | "low" | "high",
  operand: ConditionOperand | undefined,
): Record<string, unknown> {
  if (!operand) return {};
  const fields: Record<string, unknown> = { [`${prefix}_type`]: operand.type };
  if (operand.type === "price") {
    fields[`${prefix}_price_field`] = operand.priceField || "close";
    if (operand.seriesTarget && operand.seriesTarget !== "self") {
      fields[`${prefix}_series_target`] = operand.seriesTarget;
    }
    if (operand.seriesTimeframe && operand.seriesTimeframe !== "context") {
      fields[`${prefix}_series_timeframe`] = operand.seriesTimeframe;
    }
  } else if (operand.type === "indicator") {
    if (operand.indicatorAlias !== undefined) {
      fields[`${prefix}_indicator_alias`] = operand.indicatorAlias;
    }
    fields[`${prefix}_output`] = operand.indicatorOutput || "value";
    if (operand.seriesTarget && operand.seriesTarget !== "self") {
      fields[`${prefix}_series_target`] = operand.seriesTarget;
    }
    if (operand.seriesTimeframe && operand.seriesTimeframe !== "context") {
      fields[`${prefix}_series_timeframe`] = operand.seriesTimeframe;
    }
  } else if (operand.type === "value") {
    fields[`${prefix}_value`] = operand.value ?? 0;
  } else if (operand.type === "fundamental") {
    fields[`${prefix}_fundamental_field`] = operand.fundamentalField || "per";
  } else if (operand.type === "session") {
    fields[`${prefix}_session_field`] = operand.sessionField || "high";
  } else if (operand.type === "event") {
    fields[`${prefix}_event_field`] = operand.eventField || "side";
  } else if (operand.type === "calendar") {
    fields[`${prefix}_calendar_field`] = operand.calendarField || "weekday";
  }
  return fields;
}

export function buildConditionNode(
  stage: StrategyStage,
  condition: BuilderCondition,
  index: number,
): BuilderAlgorithmNode {
  const summary = summarizeCondition(condition);

  if (condition.isCandlestick) {
    return makeNode(
      `${stage}_condition_${condition.id}`,
      "condition",
      summary.title,
      conditionNodePosition(stage, index),
      summary.subtitle,
      {
        mode: "condition",
        left_type: "indicator",
        left_indicator_alias: condition.candlestickAlias,
        left_output: "value",
        ...conditionExtraData(condition),
        operator: condition.candlestickSignal === "bullish" ? "greater_than"
          : condition.candlestickSignal === "bearish" ? "less_than" : "not_equal",
        right_type: "value",
        right_value: 0,
        ...conditionScopeData(condition),
      },
    );
  }

  let normalizedOperator: string = condition.operator;
  try {
    normalizedOperator = operator_normalization(condition.operator, "condition.operator");
  } catch {
    normalizedOperator = condition.operator;
  }
  const extraData = conditionExtraData(condition);
  if (normalizedOperator !== "rising" && normalizedOperator !== "falling") {
    delete extraData.lookback_bars;
  }

  const data: Record<string, unknown> =
    normalizedOperator === "between"
      ? {
          mode: "condition",
          ...operandDataFields("left", condition.left),
          operator: normalizedOperator,
          right_type: "value",
          right_value: 0,
          ...operandDataFields("low", condition.low),
          ...operandDataFields("high", condition.high),
          ...extraData,
          ...conditionScopeData(condition),
        }
      : normalizedOperator === "rising" || normalizedOperator === "falling"
        ? {
            mode: "condition",
            ...operandDataFields("left", condition.left),
            operator: normalizedOperator,
            right_type: "value",
            right_value: 0,
            ...extraData,
            ...conditionScopeData(condition),
          }
        : {
            mode: "condition",
            ...operandDataFields("left", condition.left),
            operator: normalizedOperator,
            ...(condition.compareScalar !== undefined ? { compare_scalar: condition.compareScalar } : {}),
            ...(condition.compareOperation !== undefined ? { compare_operation: condition.compareOperation } : {}),
            ...operandDataFields("right", condition.right),
            ...extraData,
            ...conditionScopeData(condition),
          };

  return makeNode(
    `${stage}_condition_${condition.id}`,
    "condition",
    summary.title,
    conditionNodePosition(stage, index),
    summary.subtitle,
    data,
  );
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

      if (hasActiveStageAction(condition)) {
        const actionNodeId = `action_${stage}_${condition.id}`;
        const actionNode = makeNode(
          actionNodeId,
          "action",
          condition.stageAction.type === "scale_in" ? "Scale In" : "Scale Out",
          { x: conditionNode.position.x + 280, y: conditionNode.position.y },
          undefined,
          stageActionNodeData(condition.stageAction),
        );
        nodes.push(actionNode);
        edges.push({
          id: `edge_${conditionNode.id}_${actionNodeId}`,
          source: conditionNode.id,
          target: actionNodeId,
          label: condition.stageAction.type,
          branch: "true",
        });
        if (stage === "trading") {
          edges.push({
            id: `edge_${actionNodeId}_state`,
            source: actionNodeId,
            target: "state_position",
            label: "keep managing",
            branch: "default",
          });
        }
      }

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

// ============================================================
// graphToStageBuilder — 표준 스테이지 그래프를 단계 편집(stage_builder)으로 무손실 역변환한다.
// 방식: 그래프에서 단계 모델을 복원한 뒤 deriveAlgorithmGraphFromLegacy 로 다시 그래프를
// 만들어 원본과 대조한다. 어긋나는 노드·간선은 조용히 버리지 않고 사유(nodeId/edgeId)로 돌려준다.
// ============================================================

export type GraphToStageReason = { nodeId?: string; edgeId?: string; message: string };
export type GraphToStageResult =
  | {
      ok: true;
      indicators: BuilderIndicator[];
      entry: BuilderConditionGroup;
      trading?: BuilderConditionGroup;
      exit: BuilderConditionGroup;
    }
  | { ok: false; reasons: GraphToStageReason[] };

type NodeData = Record<string, unknown>;

function stableNorm(value: unknown): string {
  const walk = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === "object") {
      return Object.fromEntries(
        Object.entries(v as Record<string, unknown>)
          .filter(([, x]) => x !== undefined)
          .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
          .map(([k, x]) => [k, walk(x)]),
      );
    }
    return v;
  };
  return JSON.stringify(walk(value)) ?? "null";
}

function parseOperandData(data: NodeData, prefix: string): ConditionOperand | undefined {
  const type = data[`${prefix}_type`];
  if (typeof type !== "string") return undefined;
  const operand: Record<string, unknown> = { type };
  const map: Array<[string, string]> = [
    ["indicatorAlias", "indicator_alias"],
    ["indicatorOutput", "output"],
    ["priceField", "price_field"],
    ["fundamentalField", "fundamental_field"],
    ["sessionField", "session_field"],
    ["eventField", "event_field"],
    ["calendarField", "calendar_field"],
    ["seriesTarget", "series_target"],
    ["seriesTimeframe", "series_timeframe"],
    ["value", "value"],
  ];
  for (const [field, suffix] of map) {
    const v = data[`${prefix}_${suffix}`];
    if (v !== undefined && v !== null) operand[field] = v;
  }
  return operand as unknown as ConditionOperand;
}

function parseCandleScopeData(data: NodeData): BuilderCondition["candleScope"] | undefined {
  if (
    data.series_target === undefined &&
    data.series_timeframe === undefined &&
    data.candle_reference === undefined &&
    data.candle_offset_bars === undefined
  ) {
    return undefined;
  }
  return {
    seriesTarget: (data.series_target ?? "self") as string,
    timeframe: (data.series_timeframe ?? "context") as never,
    reference: (data.candle_reference ?? "last_closed") as never,
    ...(data.candle_offset_bars !== undefined ? { offsetBars: data.candle_offset_bars as number | string } : {}),
  };
}

const STAGE_SIZING_BASES: ReadonlyArray<BuilderStageAction["sizingBasis"]> = [
  "strategy_default",
  "fixed_quantity",
  "available_cash_pct",
  "entry_quantity_pct",
  "holding_quantity_pct",
];

function parseStageActionNodeData(data: NodeData): BuilderStageAction | undefined {
  if (data.action !== "scale_in" && data.action !== "scale_out") return undefined;
  const sizingBasis = STAGE_SIZING_BASES.includes(data.sizing_basis as BuilderStageAction["sizingBasis"])
    ? data.sizing_basis as BuilderStageAction["sizingBasis"]
    : "strategy_default";
  const value = typeof data.sizing_value === "number" || typeof data.sizing_value === "string"
    ? data.sizing_value
    : 1;
  return { type: data.action, sizingBasis, value };
}

function parseConditionData(id: string, data: NodeData, candleAliases: Set<string>): BuilderCondition | undefined {
  const base: Partial<BuilderCondition> = { id };
  if (data.negate !== undefined) base.negate = data.negate as boolean;
  if (data.temporal_kind !== undefined) {
    base.temporal = { kind: data.temporal_kind as "within_bars" | "consecutive_bars", bars: data.temporal_bars as number | string };
  }
  if (data.lookback_bars !== undefined) base.lookbackBars = data.lookback_bars as number | string;
  if (data.slope_bars !== undefined) base.slopeBars = data.slope_bars as number | string;

  const candleScope = parseCandleScopeData(data);
  const alias = data.left_indicator_alias;
  if (
    data.left_type === "indicator" && typeof alias === "string" && candleAliases.has(alias) &&
    data.left_output === "value" && data.right_type === "value" && data.right_value === 0
  ) {
    const signal = data.operator === "greater_than" ? "bullish" : data.operator === "less_than" ? "bearish" : data.operator === "not_equal" ? "detected" : undefined;
    if (!signal) return undefined;
    const condition: BuilderCondition = {
      ...base,
      id,
      isCandlestick: true,
      candlestickAlias: alias,
      candlestickSignal: signal,
      left: { type: "indicator", indicatorAlias: alias, indicatorOutput: "value" },
      operator: data.operator as BuilderCondition["operator"],
      right: { type: "value", value: 0 },
      ...(candleScope ? { candleScope } : {}),
    };
    return condition;
  }

  const left = parseOperandData(data, "left");
  const right = parseOperandData(data, "right");
  if (!left || !right || typeof data.operator !== "string") return undefined;
  const condition: BuilderCondition = { ...base, id, left, operator: data.operator as BuilderCondition["operator"], right };
  if (data.compare_scalar !== undefined) condition.compareScalar = data.compare_scalar as number;
  if (data.compare_operation !== undefined) condition.compareOperation = data.compare_operation as BuilderCondition["compareOperation"];
  if (data.operator === "between") {
    const low = parseOperandData(data, "low");
    const high = parseOperandData(data, "high");
    if (low) condition.low = low;
    if (high) condition.high = high;
  }
  if (candleScope) condition.candleScope = candleScope;
  return condition;
}

export function graphToStageBuilder(state: BuilderState): GraphToStageResult {
  const graph = state.algorithm.graph;
  const reasons: GraphToStageReason[] = [];
  const nodeById = new Map(graph.nodes.map((node) => [node.id, node] as const));
  const reportedNodes = new Set<string>();
  const reportedEdges = new Set<string>();
  const nodeReason = (nodeId: string, message: string) => {
    if (reportedNodes.has(nodeId)) return;
    reportedNodes.add(nodeId);
    reasons.push({ nodeId, message });
  };
  const edgeReason = (edgeId: string, message: string) => {
    if (reportedEdges.has(edgeId)) return;
    reportedEdges.add(edgeId);
    reasons.push({ edgeId, message });
  };

  // 평가 시작점은 표준 bar_close 하나뿐이어야 한다.
  const entrypoints = graph.entrypoints ?? [];
  if (graph.entryTrigger !== "bar_close" || entrypoints.length !== 1 || entrypoints[0].id !== "trigger_bar_close" || entrypoints[0].trigger !== "bar_close") {
    const offending = entrypoints.find((ep) => ep.id !== "trigger_bar_close" || ep.trigger !== "bar_close");
    reasons.push({
      nodeId: offending?.id,
      message: "평가 시작점이 봉 마감(bar_close) 하나가 아니라서 단계 편집으로 옮길 수 없습니다(비표준 트리거·다중 시작점).",
    });
  }

  // 특수 노드 사유를 먼저 구체적으로 밝힌다.
  for (const node of graph.nodes) {
    const data = (node.data ?? {}) as NodeData;
    if (node.kind === "state" && data.state_action !== undefined) {
      nodeReason(node.id, "상태 변수 쓰기 노드는 단계 편집으로 표현할 수 없습니다.");
    } else if (node.kind === "condition" && data.mode === "expression") {
      nodeReason(node.id, "표현식(expression) 조건 노드는 단계 편집으로 표현할 수 없습니다.");
    } else if (node.kind === "flow") {
      nodeReason(node.id, "흐름 제어 노드는 단계 편집으로 표현할 수 없습니다.");
    }
  }
  for (const edge of graph.edges) {
    if (edge.branch === "loop" && edge.id !== "edge_state_trading" && edge.id !== "edge_trading_state" && edge.id !== "edge_state_exit") {
      edgeReason(edge.id, "표준 보유 상태 연결이 아닌 반복(loop) 간선은 단계 편집으로 표현할 수 없습니다.");
    }
  }
  // 지표 복원.
  const originalIndicators = new Map(state.indicators.map((indicator) => [indicator.alias, indicator] as const));
  const candleAliases = new Set<string>();
  const indicators: BuilderIndicator[] = [];
  for (const node of graph.nodes) {
    if (node.kind !== "indicator") continue;
    const data = (node.data ?? {}) as NodeData;
    const alias = data.alias;
    if (typeof alias !== "string" || typeof data.indicator_id !== "string" || typeof data.output !== "string") {
      nodeReason(node.id, "지표 노드의 별칭·지표 식별자·출력값이 비어 있어 단계 편집으로 옮길 수 없습니다.");
      continue;
    }
    const rawId = data.indicator_id;
    const stripped = rawId.startsWith("candle_") && CANDLESTICK_IDS.has(rawId.slice(7)) ? rawId.slice(7) : rawId;
    if (stripped !== rawId) candleAliases.add(alias);
    const original = originalIndicators.get(alias);
    const displayName = node.title && node.title !== alias ? node.title : undefined;
    const rebuilt: BuilderIndicator = {
      ...(original ?? { id: alias }),
      alias,
      indicatorId: stripped,
      params: (data.params ?? {}) as BuilderIndicator["params"],
      output: data.output,
      displayName,
    };
    if (data.benchmark_target !== undefined) rebuilt.benchmarkTarget = data.benchmark_target as BuilderIndicator["benchmarkTarget"];
    else delete rebuilt.benchmarkTarget;
    if (rebuilt.displayName === undefined) delete rebuilt.displayName;
    indicators.push(rebuilt);
  }

  // 조건·그룹 복원.
  const originalConditions = new Map<string, BuilderCondition>();
  const collect = (stage: StrategyStage, group: BuilderConditionGroup | undefined) => {
    if (!group) return;
    group.conditions.forEach((condition) => originalConditions.set(`${stage}_condition_${condition.id}`, condition));
    (group.groups ?? []).forEach((child) => collect(stage, child));
  };
  collect("entry", state.entry);
  collect("trading", state.trading);
  collect("exit", state.exit);

  const incoming = new Map<string, BuilderAlgorithmGraph["edges"]>();
  for (const edge of graph.edges) {
    const list = incoming.get(edge.target) ?? [];
    list.push(edge);
    incoming.set(edge.target, list);
  }

  const visited = new Set<string>();
  const buildGroup = (stage: StrategyStage, nodeId: string, depth: number): BuilderConditionGroup | undefined => {
    const node = nodeById.get(nodeId);
    if (!node || node.kind !== "condition" || (node.data ?? {}).mode !== "logic_group" || visited.has(nodeId) || depth > 4) return undefined;
    visited.add(nodeId);
    const data = (node.data ?? {}) as NodeData;
    const group: BuilderConditionGroup = { logic: data.logic === "OR" ? "OR" : "AND", conditions: [] };
    if (data.negate !== undefined) group.negate = data.negate as boolean;
    const children: BuilderConditionGroup[] = [];
    for (const edge of incoming.get(nodeId) ?? []) {
      const source = nodeById.get(edge.source);
      if (!source || source.kind !== "condition") continue;
      const sourceData = (source.data ?? {}) as NodeData;
      if (sourceData.mode === "logic_group") {
        const child = buildGroup(stage, source.id, depth + 1);
        if (child) children.push(child);
      } else if (sourceData.mode === "condition" && source.id.startsWith(`${stage}_condition_`) && !visited.has(source.id)) {
        visited.add(source.id);
        const original = originalConditions.get(source.id);
        const conditionId = source.id.slice(`${stage}_condition_`.length);
        const originalMatches = original !== undefined &&
          stableNorm(buildConditionNode(stage, original, 0).data) === stableNorm(sourceData);
        let condition = originalMatches ? original : parseConditionData(conditionId, sourceData, candleAliases);
        if (condition) {
          const actionNodeId = `action_${stage}_${conditionId}`;
          const hasActionEdge = graph.edges.some((candidate) =>
            candidate.source === source.id &&
            candidate.target === actionNodeId &&
            candidate.branch === "true");
          const actionNode = hasActionEdge ? nodeById.get(actionNodeId) : undefined;
          const stageAction = actionNode?.kind === "action"
            ? parseStageActionNodeData((actionNode.data ?? {}) as NodeData)
            : undefined;
          if (stageAction) {
            if (stableNorm(condition.stageAction) !== stableNorm(stageAction)) {
              condition = { ...condition, stageAction };
            }
          } else if (condition.stageAction !== undefined) {
            const { stageAction: _dropped, ...withoutStageAction } = condition;
            condition = withoutStageAction;
          }
          group.conditions.push(condition);
        } else {
          nodeReason(source.id, "조건 노드의 피연산자·연산자 값이 불완전해 단계 편집으로 옮길 수 없습니다.");
        }
      }
    }
    if (children.length > 0) group.groups = children;
    return group;
  };

  const stageGroups: Array<[StrategyStage, string]> = [["entry", "condition_entry_group"], ["trading", "condition_trading_group"], ["exit", "condition_exit_group"]];
  const built: Partial<Record<StrategyStage, BuilderConditionGroup>> = {};
  for (const [stage, nodeId] of stageGroups) {
    const group = buildGroup(stage, nodeId, 1);
    if (group) built[stage] = group;
    else if (stage !== "trading") reasons.push({ nodeId, message: `${stage === "entry" ? "진입" : "청산"} 조건 결합 노드가 없거나 표준 형식이 아닙니다.` });
  }

  if (!built.entry || !built.exit) return { ok: false, reasons };
  const trading = built.trading && groupHasContent(built.trading) ? built.trading : undefined;
  const seed: AlgorithmLegacySeed = { metadata: state.metadata, indicators, entry: built.entry, trading, exit: built.exit, risk: state.risk };

  // 복원한 단계 모델에서 표준 그래프를 다시 만들어 원본과 대조한다.
  const expected = deriveAlgorithmGraphFromLegacy(seed);
  const expectedNodes = new Map(expected.nodes.map((node) => [node.id, node] as const));
  for (const node of graph.nodes) {
    const want = expectedNodes.get(node.id);
    if (!want) {
      const hint = node.kind === "trigger" ? "비표준 트리거 노드" : "표준 단계 그래프에 없는 노드(연결되지 않았거나 사용자 정의 노드)";
      nodeReason(node.id, `${hint}는 단계 편집으로 옮기면 사라지므로 전환할 수 없습니다.`);
      continue;
    }
    if (want.kind !== node.kind) {
      nodeReason(node.id, `노드 종류(${node.kind})가 표준(${want.kind})과 달라 전환할 수 없습니다.`);
    } else if (stableNorm(want.data ?? {}) !== stableNorm(node.data ?? {})) {
      const keys = new Set([...Object.keys(want.data ?? {}), ...Object.keys(node.data ?? {})]);
      const differing = [...keys].filter((key) =>
        stableNorm((want.data ?? {})[key]) !== stableNorm((node.data ?? {})[key]));
      nodeReason(node.id, `노드 상세가 단계 편집으로 표현되는 표준 값과 달라 전환할 수 없습니다(${differing.join(", ")}).`);
    }
  }
  const givenIds = new Set(graph.nodes.map((node) => node.id));
  for (const node of expected.nodes) {
    if (!givenIds.has(node.id)) nodeReason(node.id, "단계 편집에 필요한 표준 노드가 그래프에서 빠져 있어 전환할 수 없습니다.");
  }

  const edgeKey = (edge: { source: string; target: string; branch?: string }) => `${edge.source}>${edge.target}>${edge.branch ?? "default"}`;
  const remaining = new Map<string, number>();
  for (const edge of expected.edges) remaining.set(edgeKey(edge), (remaining.get(edgeKey(edge)) ?? 0) + 1);
  for (const edge of graph.edges) {
    const key = edgeKey(edge);
    const count = remaining.get(key) ?? 0;
    if (count > 0) {
      remaining.set(key, count - 1);
    } else {
      edgeReason(edge.id, `표준 연결에 없는 간선(${edge.source} → ${edge.target}, ${edge.branch ?? "default"})은 단계 편집으로 옮기면 사라지므로 전환할 수 없습니다.`);
    }
  }
  for (const edge of expected.edges) {
    const key = edgeKey(edge);
    const count = remaining.get(key) ?? 0;
    if (count > 0) {
      remaining.set(key, count - 1);
      reasons.push({ edgeId: edge.id, message: `표준 연결(${edge.source} → ${edge.target})이 그래프에서 끊겨 있어 전환할 수 없습니다.` });
    }
  }

  if (reasons.length > 0) return { ok: false, reasons };
  return { ok: true, indicators, entry: built.entry, ...(trading ? { trading } : {}), exit: built.exit };
}
