import type {
  BuilderAlgorithmNode,
  BuilderCondition,
  BuilderIndicator,
  BuilderRuntimeParam,
  ConditionOperand,
} from "@/generated/frontend-shared/strategy/builder-types";
import { GRAPH_TRIGGER_DEFINITIONS } from "@/generated/frontend-shared/strategy/runtimeSupport";
import { ALL_INDICATORS, getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import {
  attachObjectParticle,
  attachSubjectParticle,
} from "@/generated/frontend-shared/utils/korean-particles";
import {
  GRAPH_OPERATOR_TEXT,
  PRICE_FIELD_LABELS,
  compactIndicatorNameKo,
  conditionOperandLabel as sharedConditionOperandLabel,
  getIndicatorOutputLabel,
} from "./display-labels";

export interface GraphNodeTitleContext {
  nodes?: readonly BuilderAlgorithmNode[];
  edges?: readonly { source: string; target: string }[];
  indicators?: readonly BuilderIndicator[];
  runtimeParams?: readonly BuilderRuntimeParam[];
}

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
  output?: string,
): string {
  const withOutput = (label: string, indicatorId: string | undefined) => {
    const outputName = getIndicatorOutputLabel(indicatorId, output);
    return outputName ? `${label} ${outputName}` : label;
  };
  const found = indicators.find((indicator) => indicator.alias === alias);
  if (!found) {
    const nodeMatch = (() => {
      const periodMatch = /(?:^|_)(\d+)$/.exec(alias ?? "");
      if (!periodMatch) return null;
      return periodMatch[1];
    })();
    const direct = getIndicatorById(alias ?? "");
    if (direct) {
      return withOutput(compactIndicatorNameKo(direct.nameKo), direct.id);
    }
    if (nodeMatch) {
      if ((alias ?? "").startsWith("sma") || (alias ?? "").startsWith("ema")) {
        return withOutput(`${nodeMatch}일선`, alias?.startsWith("sma") ? "sma" : "ema");
      }
      if ((alias ?? "").startsWith("rsi")) return withOutput(`RSI ${nodeMatch}`, "rsi");
    }
    return withOutput(alias || "지표", undefined);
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
  if (found.displayName) return withOutput(found.displayName, indicatorId);
  if (["sma", "ema", "wma", "dema", "tema"].includes(indicatorId) && periodText) {
    return withOutput(`${periodText}일선`, indicatorId);
  }
  if (indicatorId === "rsi" && periodText) return withOutput(`RSI ${periodText}`, indicatorId);
  const baseName = definition?.nameKo ? compactIndicatorNameKo(definition.nameKo) : alias ?? "지표";
  return withOutput(periodText ? `${baseName} ${periodText}` : baseName, indicatorId);
}

function conditionOperandLabel(
  type: string,
  data: Record<string, unknown>,
  side: "left" | "right",
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
  output: string,
): string {
  const alias = String(data[`${side}_indicator_alias`] ?? "");
  const priceField = String(data[`${side}_price_field`] ?? "close") as BuilderCondition["left"]["priceField"];
  const value = data[`${side}_value`] as ConditionOperand["value"];
  const operand: ConditionOperand = type === "indicator"
    ? { type: "indicator", indicatorAlias: alias, indicatorOutput: output || undefined }
    : type === "price"
      ? { type: "price", priceField }
      : type === "value"
        ? { type: "value", value }
        : type === "fundamental"
          ? {
              type: "fundamental",
              fundamentalField: String(data[`${side}_fundamental_field`] ?? "") as ConditionOperand["fundamentalField"],
            }
          : type === "session"
            ? {
                type: "session",
                sessionField: String(data[`${side}_session_field`] ?? "") as ConditionOperand["sessionField"],
              }
            : type === "event"
              ? {
                  type: "event",
                  eventField: String(data[`${side}_event_field`] ?? "") as ConditionOperand["eventField"],
                }
              : { type: "value", value: "" };
  return sharedConditionOperandLabel(operand, indicators, runtimeParams, {
    includeOutput: true,
    aliasPatternFallback: true,
    booleanLabels: false,
    valueMissing: "",
    priceFallback: "가격",
    indicatorFallback: "지표",
    emptyFallback: "값",
    maPeriodOnly: true,
    descriptiveFields: false,
  });
}

function parseExpressionCondition(
  expression: string,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string | null {
  const cleaned = expression.trim();
  if (!cleaned) return null;
  const crossAbove = /^([A-Za-z0-9_$.]+)\s*(?:cross_above|crossAbove)\s*([A-Za-z0-9_$.]+)$/.exec(cleaned);
  if (crossAbove) {
    return `${attachSubjectParticle(expressionOperand(crossAbove[1], indicators, runtimeParams))} ${attachObjectParticle(expressionOperand(crossAbove[2], indicators, runtimeParams))} 위로 돌파`;
  }
  const crossBelow = /^([A-Za-z0-9_$.]+)\s*(?:cross_below|crossBelow)\s*([A-Za-z0-9_$.]+)$/.exec(cleaned);
  if (crossBelow) {
    return `${attachSubjectParticle(expressionOperand(crossBelow[1], indicators, runtimeParams))} ${attachObjectParticle(expressionOperand(crossBelow[2], indicators, runtimeParams))} 아래로 돌파`;
  }
  const compare = /^([A-Za-z0-9_$.]+)\s*(>=|<=|>|<|==|!=)\s*([A-Za-z0-9_$.-]+)$/.exec(cleaned);
  if (compare) {
    const operator = { ">=": "≥", "<=": "≤", ">": ">", "<": "<", "==": "=", "!=": "≠" }[compare[2]] ?? compare[2];
    return `${expressionOperand(compare[1], indicators, runtimeParams)} ${operator} ${expressionOperand(compare[3], indicators, runtimeParams)}`;
  }
  return null;
}

const KNOWN_INDICATOR_OUTPUT_IDS = new Set(
  ALL_INDICATORS.flatMap((indicator) => (indicator.outputs ?? []).map((output) => output.id)),
);

function expressionOperand(
  raw: string,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[],
): string {
  const trimmed = raw.trim();
  if (/^-?\d+(?:\.\d+)?$/.test(trimmed)) return trimmed;
  const fieldMatch = /^([A-Za-z_][A-Za-z0-9_]*)\.([A-Za-z0-9_]+)$/.exec(trimmed);
  if (fieldMatch) {
    const [, alias, output] = fieldMatch;
    if (["close", "open", "high", "low", "volume", "price"].includes(alias)) {
      return PRICE_FIELD_LABELS[alias] ?? alias;
    }
    const found = indicators.find((indicator) => indicator.alias === alias);
    if (found || ALL_INDICATORS.some((indicator) => indicator.id === alias) || KNOWN_INDICATOR_OUTPUT_IDS.has(output)) {
      return indicatorLabel(alias, indicators, runtimeParams, output);
    }
    return trimmed;
  }
  const name = trimmed;
  if (["close", "open", "high", "low", "volume", "price"].includes(name)) return PRICE_FIELD_LABELS[name] ?? name;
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
    const leftOutput = String(data.left_output ?? data.left_indicator_output ?? "");
    const rightOutput = String(data.right_output ?? data.right_indicator_output ?? "");
    const left = conditionOperandLabel(leftType, data, "left", indicators, runtimeParams, leftOutput);
    const rightType = String(data.right_type ?? "");
    const right = conditionOperandLabel(rightType, data, "right", indicators, runtimeParams, rightOutput);
    const operator = String(data.operator ?? "");
    if (operator === "cross_above") {
      return `${attachSubjectParticle(left)} ${attachObjectParticle(right)} 위로 돌파`;
    }
    if (operator === "cross_below") {
      return `${attachSubjectParticle(left)} ${attachObjectParticle(right)} 아래로 돌파`;
    }
    const symbol = GRAPH_OPERATOR_TEXT[operator] ?? operator;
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
