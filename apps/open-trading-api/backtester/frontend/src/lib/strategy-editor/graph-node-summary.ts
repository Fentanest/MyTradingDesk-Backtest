import type {
  BuilderAlgorithmNode,
  BuilderIndicator,
  BuilderRuntimeParam,
} from "@/generated/frontend-shared/strategy/builder-types";
import { GRAPH_TRIGGER_DEFINITIONS } from "@/generated/frontend-shared/strategy/runtimeSupport";
import { getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import { PRICE_FIELD_LABELS, compactIndicatorNameKo } from "./display-labels";

export interface GraphNodeTitleContext {
  nodes?: readonly BuilderAlgorithmNode[];
  edges?: readonly { source: string; target: string }[];
  indicators?: readonly BuilderIndicator[];
  runtimeParams?: readonly BuilderRuntimeParam[];
}

const OPERATOR_TEXT: Record<string, string> = {
  greater_than: ">",
  less_than: "<",
  greater_equal: "≥",
  less_equal: "≤",
  equals: "=",
  not_equal: "≠",
  breaks: "돌파",
  rising: "상승",
  falling: "하락",
};

const ACTION_TEXT: Record<string, string> = {
  buy: "매수",
  sell: "매도",
  scale_in: "추가매수",
  scale_out: "분할매도",
  set_state: "상태 갱신",
};

const RISK_RULE_TEXT: Record<string, string> = {
  time_stop: "시간 청산",
  time_window_guard: "시간대 보호",
  stop_loss: "손절",
  take_profit: "익절",
  trailing_stop: "추적 손절",
  break_even: "본전 보호",
};

const FLOW_TEXT: Record<string, string> = {
  if: "조건 분기",
  gate: "게이트",
  parallel: "병렬",
  merge: "합류",
  trading_window: "거래 시간대",
  cooldown: "쿨다운",
  loop: "반복",
};

function indicatorLabel(
  alias: string | undefined,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const found = indicators.find((indicator) => indicator.alias === alias);
  if (!found) {
    const nodeMatch = (() => {
      const periodMatch = /(?:^|_)(\d+)$/.exec(alias ?? "");
      if (!periodMatch) return null;
      return periodMatch[1];
    })();
    if (nodeMatch) {
      if ((alias ?? "").startsWith("sma") || (alias ?? "").startsWith("ema")) return `${nodeMatch}일선`;
      if ((alias ?? "").startsWith("rsi")) return `RSI ${nodeMatch}`;
    }
    return alias || "지표";
  }
  const runtimeValue = (value: unknown) => {
    if (typeof value === "string" && value.startsWith("$")) {
      const name = value.startsWith("$params.") ? value.slice("$params.".length) : value.slice(1);
      const param = runtimeParams.find((candidate) => candidate.name === name);
      return param?.defaultValue ?? value;
    }
    return value;
  };
  const indicatorId = String(runtimeValue(found.indicatorId));
  const definition = getIndicatorById(indicatorId);
  const period = runtimeValue(found.params?.period);
  const periodText = period !== undefined && period !== "" ? String(period) : "";
  if (found.displayName) return found.displayName;
  if (["sma", "ema", "wma", "dema", "tema"].includes(indicatorId) && periodText) return `${periodText}일선`;
  if (indicatorId === "rsi" && periodText) return `RSI ${periodText}`;
  const baseName = definition?.nameKo ? compactIndicatorNameKo(definition.nameKo) : alias ?? "지표";
  return periodText ? `${baseName} ${periodText}` : baseName;
}

function parseExpressionCondition(
  expression: string,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string | null {
  const cleaned = expression.trim();
  if (!cleaned) return null;
  const cross = /^([A-Za-z0-9_$.]+)\s*(?:cross_above|crossAbove)\s*([A-Za-z0-9_$.]+)$/.exec(cleaned);
  if (cross) {
    return `${expressionOperand(cross[1], indicators, runtimeParams)}이 ${expressionOperand(cross[2], indicators, runtimeParams)}을 위로 돌파`;
  }
  const compare = /^([A-Za-z0-9_$.]+)\s*(>=|<=|>|<|==|!=)\s*([A-Za-z0-9_$.-]+)$/.exec(cleaned);
  if (compare) {
    const operator = { ">=": "≥", "<=": "≤", ">": ">", "<": "<", "==": "=", "!=": "≠" }[compare[2]] ?? compare[2];
    return `${expressionOperand(compare[1], indicators, runtimeParams)} ${operator} ${expressionOperand(compare[3], indicators, runtimeParams)}`;
  }
  return null;
}

function expressionOperand(
  raw: string,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const trimmed = raw.trim();
  const fieldMatch = /^([A-Za-z0-9_]+)\.(value|signal|histogram|upper|lower|middle)$/.exec(trimmed);
  const name = fieldMatch ? fieldMatch[1] : trimmed;
  if (["close", "open", "high", "low", "volume", "price"].includes(name)) return PRICE_FIELD_LABELS[name] ?? name;
  if (/^-?\d+(?:\.\d+)?$/.test(name)) return name;
  const ind = indicators.find((indicator) => indicator.alias === name);
  if (ind || name.startsWith("sma") || name.startsWith("ema") || name.startsWith("rsi")) {
    return indicatorLabel(name, indicators, runtimeParams);
  }
  return name;
}

function conditionNodeSummary(node: BuilderAlgorithmNode, context: GraphNodeTitleContext): string | null {
  const data = (node.data ?? {}) as Record<string, unknown>;
  const indicators = context.indicators ?? [];
  const runtimeParams = context.runtimeParams ?? [];
  if (data.mode === "logic_group" || /Logic$/i.test(node.title) || / 조건 결합$/.test(node.title)) {
    const childNodes = (context.nodes ?? []).filter((candidate) =>
      candidate.kind === "condition" &&
      candidate.id !== node.id &&
      (context.edges ?? []).some((edge) => edge.source === candidate.id && edge.target === node.id),
    );
    const children = childNodes
      .map((child) => conditionNodeSummary(child, context) ?? (child.title.trim() || null))
      .filter((text): text is string => Boolean(text));
    if (children.length > 0) {
      const logic = data.logic === "OR" || node.subtitle?.startsWith("OR") ? " 또는 " : " 그리고 ";
      return children.join(logic);
    }
    if (node.id.includes("entry")) return "진입 조건 결합";
    if (node.id.includes("exit")) return "청산 조건 결합";
    if (node.id.includes("trading")) return "보유 중 조건 결합";
  }
  const leftType = String(data.left_type ?? "");
  if (leftType) {
    const left = data.left_type === "indicator"
      ? indicatorLabel(String(data.left_indicator_alias ?? ""), indicators, runtimeParams)
      : data.left_type === "price"
        ? PRICE_FIELD_LABELS[String(data.left_price_field ?? "close")] ?? "가격"
        : data.left_type === "value"
          ? String(data.left_value ?? "")
          : String(data.left_fundamental_field ?? data.left_session_field ?? data.left_event_field ?? "값");
    const rightType = String(data.right_type ?? "");
    const right = rightType === "indicator"
      ? indicatorLabel(String(data.right_indicator_alias ?? ""), indicators, runtimeParams)
      : rightType === "price"
        ? PRICE_FIELD_LABELS[String(data.right_price_field ?? "close")] ?? "가격"
        : String(data.right_value ?? "");
    const operator = String(data.operator ?? "");
    if (operator === "cross_above") return `${left}이 ${right}을 위로 돌파`;
    if (operator === "cross_below") return `${left}이 ${right}을 아래로 돌파`;
    const symbol = OPERATOR_TEXT[operator] ?? operator;
    return `${left} ${symbol} ${right}`.trim();
  }
  if (typeof data.expression === "string") {
    const parsed = parseExpressionCondition(data.expression, indicators, runtimeParams);
    if (parsed) return parsed;
    if (data.expression.trim()) return data.expression.trim();
  }
  if (node.title.trim() && !/^(조건·비교·연산|매수 조건|매도 조건)$/.test(node.title.trim())) return node.title.trim();
  return null;
}

function riskNodeSummary(node: BuilderAlgorithmNode): string {
  const subtitle = (node.subtitle ?? "").trim();
  if (subtitle && !/^(위험 규칙|활성 리스크 규칙 없음)$/.test(subtitle)) {
    const cleaned = subtitle.split(" · ").filter(Boolean).slice(0, 2).join(" · ");
    return cleaned || subtitle;
  }
  const data = (node.data ?? {}) as Record<string, unknown>;
  const rule = String(data.rule ?? "time_stop");
  const ruleLabel = RISK_RULE_TEXT[rule] ?? rule;
  if (rule === "stop_loss" || rule === "take_profit" || rule === "trailing_stop") {
    const percent = data.percent ?? (rule === "stop_loss" ? 5 : rule === "take_profit" ? 10 : 5);
    return `${ruleLabel} ${percent}%`;
  }
  if (rule === "time_stop" && data.max_bars != null) return `${ruleLabel} ${data.max_bars}봉`;
  return ruleLabel;
}

/**
 * 구조도 노드 제목을 추상 타입명 대신 실제 조건·행동 내용으로 요약한다.
 * 데이터가 비어 있으면 기존 노드 제목 또는 id로 안전하게 폴백한다.
 */
export function summarizeGraphNodeTitle(
  node: BuilderAlgorithmNode,
  context: GraphNodeTitleContext = {},
): string {
  const fallback = node.title?.trim() || node.id;
  const data = (node.data ?? {}) as Record<string, unknown>;
  if (node.kind === "condition") {
    return conditionNodeSummary(node, context) ?? fallback;
  }
  if (node.kind === "indicator") {
    const alias = String(data.alias ?? "");
    const label = indicatorLabel(alias, context.indicators ?? [], context.runtimeParams ?? []);
    if (label && label !== "지표") return label;
    if (node.title?.trim() && !/^(지표|Indicator)$/i.test(node.title.trim())) return node.title.trim();
    return fallback;
  }
  if (node.kind === "action") {
    const action = String(data.action ?? "");
    if (ACTION_TEXT[action]) return ACTION_TEXT[action];
    if (/buy/i.test(node.title ?? "")) return "매수";
    if (/sell/i.test(node.title ?? "")) return "매도";
    if (/trading/i.test(node.title ?? "")) return "보유 중 행동";
    return fallback;
  }
  if (node.kind === "risk") return riskNodeSummary(node);
  if (node.kind === "trigger") {
    const trigger = String(data.trigger ?? "");
    return GRAPH_TRIGGER_DEFINITIONS.find((definition) => definition.value === trigger)?.label
      ?? (node.title?.trim() || "평가 시점");
  }
  if (node.kind === "state") {
    return String(data.variable ?? node.title?.trim() ?? fallback);
  }
  if (node.kind === "flow") {
    const flow = String(data.flow ?? "");
    const label = FLOW_TEXT[flow] ?? node.title?.trim() ?? fallback;
    return data.bars != null ? `${label} ${data.bars}봉` : label;
  }
  return fallback;
}

export const GRAPH_LEGEND_GROUPS = [
  { key: "when", label: "언제", kinds: ["trigger", "flow"] },
  { key: "condition", label: "조건", kinds: ["indicator", "condition", "state"] },
  { key: "action", label: "행동", kinds: ["action", "risk"] },
] as const;
