import type {
  BuilderAlgorithmGraph,
  BuilderCondition,
  BuilderConditionGroup,
  ConditionOperandType,
} from "@/generated/frontend-shared/strategy/builder-types";
import { CROSS_OPERATORS } from "@/generated/frontend-shared/strategy/builder-shared";

export type PrimitiveRecommendationTarget =
  | "timing"
  | "entry"
  | "trading"
  | "exit"
  | null;

export interface PrimitiveRecommendation {
  id: string;
  family: "비교" | "논리" | "수학" | "입력" | "제어";
  title: string;
  detail: string;
  target: PrimitiveRecommendationTarget;
}

export interface PrimitiveInventory {
  operators: string[];
  operandTypes: ConditionOperandType[];
  groupLogic: Array<"AND" | "OR">;
  connectedNodeCount: number;
  nodeCount: number;
  hasLoop: boolean;
  hasArithmeticExpression: boolean;
}

export interface PrimitiveAnalysis {
  inventory: PrimitiveInventory;
  recommendations: PrimitiveRecommendation[];
}

type PrimitiveAnalysisInput = {
  goal: string;
  entry: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
  exit: BuilderConditionGroup;
  graph: BuilderAlgorithmGraph;
};

const RATIO_INDICATOR_IDS = new Set(["disparity", "roc"]);

const UP_OPERATORS = new Set(["greater_than", "greater_equal", "cross_above"]);
const DOWN_OPERATORS = new Set(["less_than", "less_equal", "cross_below"]);

function conditionRows(input: PrimitiveAnalysisInput) {
  return [
    ...input.entry.conditions.map((condition) => ({ stage: "entry" as const, condition })),
    ...(input.trading?.conditions ?? []).map((condition) => ({ stage: "trading" as const, condition })),
    ...input.exit.conditions.map((condition) => ({ stage: "exit" as const, condition })),
  ];
}

function conditionOperandTypes(condition: BuilderCondition): ConditionOperandType[] {
  if (condition.isCandlestick) return ["indicator"];
  return [condition.left.type, condition.right.type];
}

function hasScopedOperand(condition: BuilderCondition): boolean {
  return [condition.left, condition.right].some(
    (operand) =>
      Boolean(operand.seriesTarget && operand.seriesTarget !== "self") ||
      Boolean(operand.seriesTimeframe && operand.seriesTimeframe !== "context"),
  );
}

function graphExpressions(graph: BuilderAlgorithmGraph): string[] {
  return graph.nodes
    .filter((node) => node.kind === "condition" && node.data?.mode === "expression")
    .map((node) => node.data?.expression)
    .filter((value): value is string => typeof value === "string" && value.trim().length > 0);
}

export function analyzePrimitiveStructure(
  input: PrimitiveAnalysisInput,
): PrimitiveAnalysis {
  const rows = conditionRows(input);
  const operators = [...new Set(rows.map(({ condition }) => condition.operator))].sort();
  const operandTypes = [
    ...new Set(rows.flatMap(({ condition }) => conditionOperandTypes(condition))),
  ].sort() as ConditionOperandType[];
  const groups = [input.entry, input.trading, input.exit].filter(
    (group): group is BuilderConditionGroup => Boolean(group && group.conditions.length > 0),
  );
  const groupLogic = [...new Set(groups.map((group) => group.logic))].sort();
  const connectedNodeIds = new Set(
    input.graph.edges.flatMap((edge) => [edge.source, edge.target]),
  );
  const expressions = graphExpressions(input.graph);
  const inventory: PrimitiveInventory = {
    operators,
    operandTypes,
    groupLogic,
    connectedNodeCount: input.graph.nodes.filter((node) => connectedNodeIds.has(node.id)).length,
    nodeCount: input.graph.nodes.length,
    hasLoop: input.graph.edges.some((edge) => edge.branch === "loop"),
    hasArithmeticExpression: expressions.some((expression) => /(?:^|[\s(])[-+*/%](?:[\s(]|$)|\w\s*[-+*/%]\s*\w/.test(expression)),
  };
  const recommendations: PrimitiveRecommendation[] = [];
  const goal = input.goal.toLocaleLowerCase("ko-KR");

  if (input.entry.conditions.length === 0) {
    recommendations.push({
      id: "entry-comparison",
      family: "비교",
      title: "진입 비교 조건 추가",
      detail: "진입 조건에 비교 대상과 연산자를 입력하세요.",
      target: "entry",
    });
  }

  const entryOperators = new Set(input.entry.conditions.map((condition) => condition.operator));
  const exitOperators = new Set(input.exit.conditions.map((condition) => condition.operator));
  const entryHasUp = [...entryOperators].some((operator) => UP_OPERATORS.has(operator));
  const exitHasDown = [...exitOperators].some((operator) => DOWN_OPERATORS.has(operator));
  if (input.entry.conditions.length > 0 && input.exit.conditions.length === 0) {
    recommendations.push({
      id: "inverse-exit",
      family: "제어",
      title: "진입과 반대되는 청산 조건",
      detail: "진입과 반대되는 조건(예: 상향돌파↔하향돌파)을 추가해 청산 시점을 정하세요.",
      target: "exit",
    });
  } else if (entryHasUp && !exitHasDown) {
    recommendations.push({
      id: "inverse-exit-direction",
      family: "제어",
      title: "상승 진입의 역방향 청산",
      detail: "진입은 상승 조건인데 청산에 하락·하향돌파 조건이 없습니다.",
      target: "exit",
    });
  }

  if (
    rows.length > 0 &&
    !operators.some((operator) => CROSS_OPERATORS.some((value) => value === operator)) &&
    /(돌파|교차|크로스|breakout|cross|추세 전환)/.test(goal)
  ) {
    recommendations.push({
      id: "temporal-cross",
      family: "비교",
      title: "정적 임계값 대신 교차 연산",
      detail: "전략 목표에 맞는 상향돌파·하향돌파 연산자를 선택하세요.",
      target: "entry",
    });
  }

  if (
    /(또는|대안|둘 중|either|alternative|fallback)/.test(goal) &&
    !groups.some((group) => group.logic === "OR" && group.conditions.length >= 2)
  ) {
    recommendations.push({
      id: "alternative-or",
      family: "논리",
      title: "대안 경로를 OR로 분리",
      detail: "목표는 대안 진입을 말하지만 실제 다중 조건 그룹에는 OR 제어가 없습니다.",
      target: "entry",
    });
  }

  if (
    /(확인|필터|동시에|confirm|filter|confluence)/.test(goal) &&
    !groups.some((group) => group.logic === "AND" && group.conditions.length >= 2)
  ) {
    recommendations.push({
      id: "confirmation-and",
      family: "논리",
      title: "확인 조건을 AND로 결합",
      detail: "목표는 확인/필터를 요구하지만 두 개 이상의 실제 조건을 묶는 AND 제어가 없습니다.",
      target: "entry",
    });
  }

  const hasEventOperand = rows.some(({ condition }) =>
    conditionOperandTypes(condition).includes("event"),
  );
  const eventEntrypoint = input.graph.entrypoints.some((entrypoint) =>
    ["order_fill", "position_closed"].includes(entrypoint.trigger),
  );
  if (eventEntrypoint && !hasEventOperand) {
    recommendations.push({
      id: "event-operand",
      family: "입력",
      title: "체결 정보 비교 대상 연결",
      detail: "체결·청산 시 평가하도록 설정했지만 매매 방향, 체결 수량·가격을 비교하는 조건이 없습니다.",
      target: "trading",
    });
  }

  if (
    /(멀티.?타임|상위.?봉|레짐|시장 대비|multi.?time|regime|benchmark)/.test(goal) &&
    !rows.some(({ condition }) => hasScopedOperand(condition))
  ) {
    recommendations.push({
      id: "series-scope",
      family: "입력",
      title: "시장·상위 주기 비교 대상",
      detail: "시장 흐름·상위 주기를 비교하려면 해당 시계열을 비교 대상으로 선택하세요.",
      target: "entry",
    });
  }

  // 비율·변화율을 직접 내는 지표(이격도=현재가÷이동평균×100, 변화율)는 그 자체가 비율 계산이다.
  const hasRatioIndicator = input.graph.nodes.some(
    (node) => node.kind === "indicator" && RATIO_INDICATOR_IDS.has(String(node.data?.indicator_id ?? "")),
  );
  if (
    /(차이|비율|스프레드|가중|합성|difference|ratio|spread|weighted)/.test(goal) &&
    !inventory.hasArithmeticExpression &&
    !hasRatioIndicator
  ) {
    recommendations.push({
      id: "arithmetic-expression",
      family: "수학",
      title: "비율 지표로 비교",
      detail: "차이·비율 비교는 이격도(현재가÷이동평균×100)나 변화율 지표를 추가해 조건으로 만들 수 있습니다.",
      target: null,
    });
  }

  const unusedIndicators = input.graph.nodes.filter(
    (node) =>
      node.kind === "indicator" &&
      !input.graph.edges.some((edge) => edge.source === node.id),
  );
  if (unusedIndicators.length > 0) {
    recommendations.push({
      id: "connect-unused-indicators",
      family: "입력",
      title: `미연결 지표 ${unusedIndicators.length}개를 비교 대상으로 연결`,
      detail: `연결선이 없는 지표: ${unusedIndicators.slice(0, 3).map((node) => node.title).join(", ")}`,
      target: "entry",
    });
  }

  // 보유 중 조건이 없으면 「보유 중 관리」 동작 칸은 비어 있는 자리일 뿐 실행 경로가 아니다
  // (실행 엔진은 stage_builder 문서를 단계에서 다시 만들고 보유 중 조건이 있을 때만 이 동작을 둔다).
  const hasTradingConditions = (input.trading?.conditions.length ?? 0) > 0;
  const disconnectedControlNodes = input.graph.nodes.filter(
    (node) =>
      ["condition", "flow", "action"].includes(node.kind) &&
      !connectedNodeIds.has(node.id) &&
      !(node.id === "action_manage" && !hasTradingConditions),
  );
  if (disconnectedControlNodes.length > 0) {
    recommendations.push({
      id: "connect-control-path",
      family: "제어",
      title: `연결되지 않은 조건·동작 ${disconnectedControlNodes.length}개 점검`,
      detail: "조건·분기·동작 블록의 연결선이 누락되어 실행되지 않습니다.",
      target: disconnectedControlNodes.some((node) => node.data?.stage === "exit" || node.id.startsWith("exit_condition_") || node.id === "condition_exit_group" || node.id === "action_sell") ? "exit" : "entry",
    });
  }

  if ((input.trading?.conditions.length ?? 0) > 0 && !inventory.hasLoop) {
    recommendations.push({
      id: "trading-loop",
      family: "제어",
      title: "보유 상태 반복 연결",
      detail: "보유 중 조건을 다음 평가에서도 확인할 수 있도록 반복 연결선을 추가하세요.",
      target: "trading",
    });
  }

  return { inventory, recommendations };
}
