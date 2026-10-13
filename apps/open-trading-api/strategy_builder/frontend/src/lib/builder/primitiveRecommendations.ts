import type {
  BuilderAlgorithmGraph,
  BuilderCondition,
  BuilderConditionGroup,
  ConditionOperandType,
} from "@/types/builder";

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

const UP_OPERATORS = new Set(["greater_than", "greater_equal", "cross_above"]);
const DOWN_OPERATORS = new Set(["less_than", "less_equal", "cross_below"]);
const CROSS_OPERATORS = new Set(["cross_above", "cross_below"]);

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
      title: "진입 IF 판정 추가",
      detail: "진입 조건의 좌·우 operand와 비교 연산자가 없어 그래프가 주문 진입을 결정할 수 없습니다.",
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
      title: "NOT 역할의 반대 청산 판정",
      detail: "진입 비교의 역조건(예: 상향돌파↔하향돌파)을 청산 IF로 두어 포지션의 종료 경로를 완성하세요.",
      target: "exit",
    });
  } else if (entryHasUp && !exitHasDown) {
    recommendations.push({
      id: "inverse-exit-direction",
      family: "제어",
      title: "상승 진입의 역방향 청산",
      detail: "실제 진입 operator는 상승 방향인데 청산 그래프에 하락/하향돌파 operator가 없습니다.",
      target: "exit",
    });
  }

  if (
    rows.length > 0 &&
    !operators.some((operator) => CROSS_OPERATORS.has(operator)) &&
    /(돌파|교차|크로스|breakout|cross|추세 전환)/.test(goal)
  ) {
    recommendations.push({
      id: "temporal-cross",
      family: "비교",
      title: "정적 임계값 대신 교차 연산",
      detail: "목표에는 돌파/교차가 있지만 실제 condition operator에는 상향돌파·하향돌파가 없습니다.",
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
      title: "체결 이벤트 operand 연결",
      detail: "order_fill/position_closed 트리거가 있으나 side·fill_qty·fill_price 같은 event operand를 읽는 조건이 없습니다.",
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
      title: "시장·상위주기 series operand",
      detail: "목표에는 레짐/상위주기 문맥이 있지만 실제 operand는 self/context 시리즈만 사용합니다.",
      target: "entry",
    });
  }

  if (
    /(차이|비율|스프레드|가중|합성|difference|ratio|spread|weighted)/.test(goal) &&
    !inventory.hasArithmeticExpression
  ) {
    recommendations.push({
      id: "arithmetic-expression",
      family: "수학",
      title: "산술 expression 노드 필요",
      detail: "목표는 차이·비율·가중 합성을 요구하지만 실제 graph expression에는 +, −, ×, ÷ 연산이 없습니다. 현재 폼 조건만으로 의미를 축약하지 마세요.",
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
      title: `미연결 지표 ${unusedIndicators.length}개를 operand로 연결`,
      detail: `그래프 edge가 없는 지표: ${unusedIndicators.slice(0, 3).map((node) => node.title).join(", ")}`,
      target: "entry",
    });
  }

  const disconnectedControlNodes = input.graph.nodes.filter(
    (node) =>
      ["condition", "flow", "action"].includes(node.kind) &&
      !connectedNodeIds.has(node.id),
  );
  if (disconnectedControlNodes.length > 0) {
    recommendations.push({
      id: "connect-control-path",
      family: "제어",
      title: `끊긴 제어 노드 ${disconnectedControlNodes.length}개 점검`,
      detail: "condition/flow/action 노드가 어떤 edge에도 연결되지 않아 실행 경로에 참여하지 않습니다.",
      target: disconnectedControlNodes.some((node) => node.data?.stage === "exit" || node.id.startsWith("exit_condition_") || node.id === "condition_exit_group" || node.id === "action_sell") ? "exit" : "entry",
    });
  }

  if ((input.trading?.conditions.length ?? 0) > 0 && !inventory.hasLoop) {
    recommendations.push({
      id: "trading-loop",
      family: "제어",
      title: "보유 상태 피드백 loop 연결",
      detail: "트레이딩 스테이지 조건이 있지만 graph edge에 loop branch가 없어 다음 평가로 상태가 되돌아오지 않습니다.",
      target: "trading",
    });
  }

  return { inventory, recommendations };
}
