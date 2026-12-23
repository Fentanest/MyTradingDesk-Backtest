/**
 * D568 스마트 UX(S1~S6)의 순수 표시 헬퍼.
 *
 * 기본 상태에서는 아무것도 만들지 않고(Idle Zero-Clutter), 사용자가 옵션을
 * 켜거나 함정 상태에 들어간 순간에만 짧은 1줄 칩·실시간 수식·교정 문구를
 * 돌려준다.
 */
import type {
  BuilderCondition,
  BuilderIndicator,
  BuilderRuntimeParam,
  BuilderTemporal,
  ConditionOperand,
  ConditionOperator,
} from "@/generated/frontend-shared/strategy/builder-types";
import { OPERATOR_OPTIONS, OPERATOR_SENTENCE_LABELS } from "@/generated/frontend-shared/strategy/builder-types";
import { getIndicatorById } from "@/generated/frontend-shared/strategy/constants";
import { barsProblem } from "./conditionGroupHelpers";
import { PRICE_FIELD_LABELS, compactIndicatorNameKo } from "./display-labels";

export const LEGACY_BREAKS_LABEL = "초과 (이전 호환 · >와 동일)";

/** S1: 일반 연산자 목록에서 중복 `breaks`를 숨긴다. 저장된 조건이 breaks일 때만 호환 항목을 유지한다. */
export function getVisibleOperators(operator: ConditionOperator): { value: ConditionOperator; label: string }[] {
  if (operator === "breaks") {
    return OPERATOR_OPTIONS.map((option) => ({
      value: option.value,
      label: option.value === "breaks" ? LEGACY_BREAKS_LABEL : OPERATOR_SENTENCE_LABELS[option.value],
    }));
  }
  return OPERATOR_OPTIONS
    .filter((option) => option.value !== "breaks")
    .map((option) => ({ value: option.value, label: OPERATOR_SENTENCE_LABELS[option.value] }));
}

const OPERATOR_SYMBOLS: Record<ConditionOperator, string> = {
  greater_than: ">",
  less_than: "<",
  greater_equal: "≥",
  less_equal: "≤",
  cross_above: "상향돌파",
  cross_below: "하향돌파",
  equals: "=",
  not_equal: "≠",
  breaks: ">",
  between: "범위",
  rising: "연속 상승",
  falling: "연속 하락",
};

function resolveRuntimeValue(value: unknown, runtimeParams: readonly BuilderRuntimeParam[]): unknown {
  if (typeof value !== "string" || !value.startsWith("$")) return value;
  const name = value.startsWith("$params.") ? value.slice("$params.".length) : value.slice(1);
  const param = runtimeParams.find((candidate) => candidate.name === name);
  return param?.defaultValue !== undefined ? param.defaultValue : value;
}

/** 조건 피연산자를 수식 칩에 넣을 짧은 이름으로 바꾼다. 예: 20일선, 종가, 30 */
export function conditionOperandLabel(
  operand: ConditionOperand | undefined,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[] = [],
): string {
  if (!operand) return "비교값";
  if (operand.type === "price") {
    return PRICE_FIELD_LABELS[operand.priceField ?? "close"] ?? "종가";
  }
  if (operand.type === "indicator") {
    const alias = operand.indicatorAlias ?? "";
    const found = indicators.find((indicator) => indicator.alias === alias);
    if (found) {
      const displayName = found.displayName?.trim();
      if (displayName) return displayName;
      const definition = getIndicatorById(String(resolveRuntimeValue(found.indicatorId, runtimeParams))) ?? getIndicatorById(found.indicatorId);
      const base = definition?.nameKo ? compactIndicatorNameKo(definition.nameKo) : (found.alias || alias || "지표");
      const period = resolveRuntimeValue(found.params?.period, runtimeParams);
      return period !== undefined && period !== "" ? `${base} ${period}` : base;
    }
    const definition = getIndicatorById(alias);
    return definition?.nameKo ? compactIndicatorNameKo(definition.nameKo) : (alias || "지표");
  }
  if (operand.type === "value") {
    const value = resolveRuntimeValue(operand.value, runtimeParams);
    if (value === undefined || value === null || value === "") return "비교값";
    if (typeof value === "boolean") return value ? "참" : "거짓";
    return String(value);
  }
  if (operand.type === "fundamental") return String(operand.fundamentalField ?? "펀더멘털");
  if (operand.type === "session") return `당일 ${operand.sessionField ?? "고가"}`;
  if (operand.type === "event") return String(operand.eventField ?? "체결");
  if (operand.type === "calendar") return "거래 요일";
  return "비교값";
}

// ── S2: 기울기 기간(봉) 실시간 수식 + 단위 불일치 1클릭 가드레일 ─────────────

export const SLOPE_UNIT_MISMATCH_TEXT = "기울기는 봉당 변화량이라 가격·지표와 단위가 달라요";
export const SLOPE_UNIT_MISMATCH_FIX_LABEL = "비교값 0으로";

export function isValidSlopeBars(slopeBars: number | string | undefined): boolean {
  if (slopeBars === undefined) return false;
  return barsProblem(slopeBars, 2) === null;
}

export function slopeLivePreviewText(
  condition: BuilderCondition,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[] = [],
): string | null {
  if (!isValidSlopeBars(condition.slopeBars)) return null;
  const left = conditionOperandLabel(condition.left, indicators, runtimeParams);
  if (condition.operator === "between") {
    const low = conditionOperandLabel(condition.low, indicators, runtimeParams);
    const high = conditionOperandLabel(condition.high, indicators, runtimeParams);
    return `${left}(${condition.slopeBars}봉 기울기) ${low} ~ ${high}`;
  }
  const right = conditionOperandLabel(condition.right, indicators, runtimeParams);
  const operator = OPERATOR_SYMBOLS[condition.operator] ?? condition.operator;
  return `${left}(${condition.slopeBars}봉 기울기) ${operator} ${right}`;
}

export function shouldShowSlopeUnitMismatchGuard(condition: BuilderCondition): boolean {
  if (!isValidSlopeBars(condition.slopeBars)) return false;
  if (condition.operator === "between" || condition.operator === "rising" || condition.operator === "falling") {
    return false;
  }
  return condition.right.type === "price" || condition.right.type === "indicator";
}

// ── S3: 오른쪽 값 보정 실시간 수식 ─────────────────────────────────────────

export function compareOperationProblem(operation?: string, scalar?: number): string | null {
  if (!operation) return scalar === undefined ? null : "보정 방식을 고르거나 숫자를 지우세요.";
  if (scalar === undefined || !Number.isFinite(scalar)) return "보정 숫자를 입력하세요.";
  if (operation === "div" && scalar === 0) return "0으로 나눌 수 없습니다.";
  return null;
}

function formatScalar(value: number): string {
  return Number.isInteger(value) ? String(value) : String(Number(value.toFixed(6)));
}

export function compareOperationPreviewText(
  rightLabel: string,
  operation?: "mul" | "div" | "add" | "sub",
  scalar?: number,
): string | null {
  if (!operation) return null;
  if (compareOperationProblem(operation, scalar) !== null) return null;
  const value = scalar as number;
  const scalarText = formatScalar(value);
  if (operation === "mul") {
    if (value > 0 && value < 2 && value !== 1) {
      const pct = Number(((value - 1) * 100).toFixed(2));
      const pctText = pct > 0 ? `+${pct}%` : `${String(pct).replace("-", "−")}%`;
      return `→ ${rightLabel} × ${scalarText} (${pctText})`;
    }
    return `→ ${rightLabel} × ${scalarText}`;
  }
  if (operation === "div") return `→ ${rightLabel} ÷ ${scalarText}`;
  if (operation === "add") return `→ ${rightLabel} + ${scalarText}`;
  return `→ ${rightLabel} − ${scalarText}`;
}

// ── S4: 그룹 NOT 드모르간 1줄 번역 ──────────────────────────────────────────

export function groupNegateHint(logic: "AND" | "OR"): string {
  return logic === "AND"
    ? "NOT(AND) · 조건 중 하나라도 거짓이면 참"
    : "NOT(OR) · 모든 조건이 거짓일 때만 참";
}

// ── S5: 시간 조건 인라인 요약 ──────────────────────────────────────────────

export function temporalPreviewText(temporal?: BuilderTemporal): string | null {
  if (!temporal) return null;
  if (barsProblem(temporal.bars, 1) !== null) return null;
  const bars = String(temporal.bars);
  return temporal.kind === "within_bars"
    ? `최근 ${bars}봉 중 1번이라도 맞으면 유지`
    : `${bars}봉 연속 맞을 때만 참`;
}

// ── S6: 비교 대상·봉 기준 동적 축·리페인팅 힌트 ─────────────────────────────

export const FORMING_REPAINT_HINT_TEXT = "진행 중인 봉은 마감 전까지 값이 바뀌어 신호가 흔들릴 수 있어요";

export function shouldShowFormingRepaintHint(
  reference: string,
  seriesTarget: string,
  timeframe: string,
): boolean {
  return reference === "forming" && seriesTarget === "self" && timeframe === "context";
}

export function closedOffsetAxisLabel(
  targetText: string,
  timeframeText: string,
  isDefaultAxis: boolean,
): string {
  return isDefaultAxis
    ? "실행 봉 기준 최근 완성봉에서 몇 봉 전"
    : `[${targetText} · ${timeframeText}] 기준 최근 완성봉에서 몇 봉 전`;
}
