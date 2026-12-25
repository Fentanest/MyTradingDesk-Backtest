/**
 * 전략 편집기 표시 라벨 공용 헬퍼.
 *
 * 가격 필드 한국어 라벨, 지표 이름 압축(영문 약어 뒤 괄호 설명 제거), 조건 편집기
 * 지표 옵션 라벨, 장중 분봉 전용 지표 판별을 한 곳에 둔다.
 */
import type {
  BuilderCondition,
  BuilderIndicator,
  BuilderRuntimeParam,
  ConditionOperand,
  ConditionOperator,
} from "@/generated/frontend-shared/strategy/builder-types";
import {
  CANDLESTICK_PATTERNS,
  PRICE_FIELD_LABELS,
  getIndicatorById,
} from "@/generated/frontend-shared/strategy/constants";
import { WEEKDAY_FULL_LABELS } from "./conditionGroupHelpers";
import type { WtsCompatibilityTone } from "./wts-compat";

export { PRICE_FIELD_LABELS } from "@/generated/frontend-shared/strategy/constants";

/**
 * 영문 약어 뒤 괄호 설명만 떼어 요약·스트립·드롭다운에 간결하게 쓴다.
 * 예: `"RSI (상대강도지수)"` → `"RSI"`, `"MACD (이동평균 수렴·발산)"` → `"MACD"`.
 * 한글 시작 이름(`"와일더 이동평균 (RMA)"`)은 그대로 둔다.
 */
export function compactIndicatorNameKo(nameKo: string): string {
  return nameKo.replace(/^([A-Z][A-Z0-9]*)\s*\([^)]+\)$/, "$1");
}

/** 비-`value` 출력의 한국어 표시명. `value`·미지정은 null(별도 표시 없음). */
export function getIndicatorOutputLabel(
  indicatorId: string | undefined,
  outputId: string | undefined,
): string | null {
  if (!outputId || outputId === "value") return null;
  return getIndicatorById(indicatorId ?? "")?.outputs.find((output) => output.id === outputId)?.name ?? outputId;
}

/** 캔들스틱 별칭(`morning_star_1` 등)에서 숫자 접미사를 떼어 한국어 패턴명을 찾는다. */
export function candlestickPatternLabel(alias: string): string {
  const pattern = CANDLESTICK_PATTERNS.find((candidate) => candidate.id === alias.replace(/_\d+$/, ""));
  return pattern?.nameKo ?? pattern?.name ?? alias;
}

export function getIndicatorDisplayName(indicator: BuilderIndicator): string {
  if (indicator.displayName) return indicator.displayName;

  const def = getIndicatorById(indicator.indicatorId);
  if (!def) return indicator.alias;

  const baseName = compactIndicatorNameKo(def.nameKo);
  const mainParam = Object.values(indicator.params)[0];
  const paramStr = mainParam !== undefined ? `(${mainParam})` : "";
  return `${baseName}${paramStr}`;
}

export function buildIndicatorNameCounts(indicators: BuilderIndicator[]): Map<string, number> {
  const counts = new Map<string, number>();
  indicators.forEach((indicator) => {
    const name = getIndicatorDisplayName(indicator);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  });
  return counts;
}

export function getIndicatorOptionLabel(indicator: BuilderIndicator, counts: Map<string, number>): string {
  const displayName = getIndicatorDisplayName(indicator);
  return (counts.get(displayName) ?? 0) > 1 ? `${displayName} · ${indicator.alias}` : displayName;
}

/** 일봉 전략에서 장중 분봉 전용 지표에만 띄우는 1줄 컨텍스트 칩 대상. */
export const INTRADAY_ONLY_INDICATOR_IDS = new Set(["time_window_guard", "opening_range", "session_vwap"]);

export function isIntradayOnlyIndicator(indicatorId: string): boolean {
  return INTRADAY_ONLY_INDICATOR_IDS.has(indicatorId);
}

/** `$name`/`$params.name` 참조를 런타임 매개변수 기본값으로 치환한다. */
export function resolveRuntimeValue(
  value: unknown,
  runtimeParams: readonly BuilderRuntimeParam[],
): unknown {
  if (typeof value !== "string" || !value.startsWith("$")) return value;
  const name = value.startsWith("$params.") ? value.slice("$params.".length) : value.slice(1);
  const param = runtimeParams.find((candidate) => candidate.name === name);
  return param?.defaultValue !== undefined ? param.defaultValue : value;
}

/** 요일 숫자(1=월 … 7=일) 또는 숫자 문자열을 한국어 요일명으로 바꾼다. */
export function formatWeekdayValue(
  value: unknown,
  runtimeParams: readonly BuilderRuntimeParam[],
): string | null {
  const resolved = resolveRuntimeValue(value, runtimeParams);
  const number = typeof resolved === "number"
    ? resolved
    : typeof resolved === "string" && /^\d+$/.test(resolved) ? Number(resolved) : NaN;
  return Number.isInteger(number) && number >= 1 && number <= 7 ? WEEKDAY_FULL_LABELS[number] ?? null : null;
}

/** 표면별 연산자 라벨. 값은 기존 화면 문구를 그대로 보존한다. */
export const OPERATOR_SYMBOLS: Record<ConditionOperator, string> = {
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

export const OPERATOR_WORDS: Record<ConditionOperator, string> = {
  greater_than: ">",
  less_than: "<",
  greater_equal: "≥",
  less_equal: "≤",
  cross_above: "상향돌파",
  cross_below: "하향돌파",
  equals: "=",
  not_equal: "≠",
  breaks: "초과",
  between: "범위",
  rising: "연속 상승",
  falling: "연속 하락",
};

export const GRAPH_OPERATOR_TEXT: Record<string, string> = {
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

export const COMPATIBILITY_BADGE_CLASS: Record<WtsCompatibilityTone, string> = {
  compatible: "ds-badge--success",
  warning: "ds-badge--warning",
  incompatible: "ds-badge--danger",
  unavailable: "ds-badge--danger",
  unknown: "ds-badge--muted",
};

export function indicatorOperand(
  indicator: Pick<BuilderIndicator, "alias"> | string,
  output = "value",
): ConditionOperand {
  return {
    type: "indicator",
    indicatorAlias: typeof indicator === "string" ? indicator : indicator.alias,
    indicatorOutput: output,
  };
}

export interface ConditionOperandLabelOptions {
  includeOutput?: boolean;
  aliasPatternFallback?: boolean;
  booleanLabels?: boolean;
  valueMissing?: string;
  priceFallback?: string;
  indicatorFallback?: string;
  emptyFallback?: string;
  maPeriodOnly?: boolean;
  descriptiveFields?: boolean;
  calendarLabel?: string;
}

/** 조건 피연산자를 수식 칩·그래프 노드용 짧은 이름으로 바꾼다. */
export function conditionOperandLabel(
  operand: ConditionOperand | undefined,
  indicators: readonly BuilderIndicator[],
  runtimeParams: readonly BuilderRuntimeParam[] = [],
  options: ConditionOperandLabelOptions = {},
): string {
  const includeOutput = options.includeOutput ?? false;
  const aliasPatternFallback = options.aliasPatternFallback ?? false;
  const booleanLabels = options.booleanLabels ?? true;
  const valueMissing = options.valueMissing ?? "비교값";
  const priceFallback = options.priceFallback ?? "종가";
  const indicatorFallback = options.indicatorFallback ?? "지표";
  const emptyFallback = options.emptyFallback ?? "비교값";
  if (!operand) return emptyFallback;

  if (operand.type === "price") {
    return PRICE_FIELD_LABELS[operand.priceField ?? "close"] ?? priceFallback;
  }
  if (operand.type === "indicator") {
    const alias = operand.indicatorAlias ?? "";
    const found = indicators.find((indicator) => indicator.alias === alias);
    const withOutput = (label: string, indicatorId: string | undefined) => {
      if (!includeOutput) return label;
      const outputName = getIndicatorOutputLabel(indicatorId, operand.indicatorOutput);
      return outputName ? `${label} ${outputName}` : label;
    };
    if (!found) {
      const direct = getIndicatorById(alias);
      if (direct) return withOutput(compactIndicatorNameKo(direct.nameKo), direct.id);
      if (aliasPatternFallback) {
        const periodMatch = /(?:^|_)(\d+)$/.exec(alias);
        if (periodMatch) {
          const period = periodMatch[1];
          if (alias.startsWith("sma") || alias.startsWith("ema")) {
            return withOutput(`${period}일선`, alias.startsWith("sma") ? "sma" : "ema");
          }
          if (alias.startsWith("rsi")) return withOutput(`RSI ${period}`, "rsi");
        }
      }
      return withOutput(alias || indicatorFallback, undefined);
    }
    const displayName = found.displayName?.trim();
    const indicatorId = String(resolveRuntimeValue(found.indicatorId, runtimeParams));
    if (displayName) return withOutput(displayName, indicatorId);
    const definition = getIndicatorById(indicatorId) ?? getIndicatorById(found.indicatorId);
    const base = definition?.nameKo ? compactIndicatorNameKo(definition.nameKo) : (found.alias || alias || indicatorFallback);
    const period = resolveRuntimeValue(found.params?.period, runtimeParams);
    const periodText = period !== undefined && period !== "" ? String(period) : "";
    if (options.maPeriodOnly && periodText && ["sma", "ema", "wma", "dema", "tema"].includes(indicatorId)) {
      return withOutput(`${periodText}일선`, indicatorId);
    }
    if (options.maPeriodOnly && periodText && indicatorId === "rsi") {
      return withOutput(`RSI ${periodText}`, indicatorId);
    }
    return withOutput(periodText ? `${base} ${periodText}` : base, indicatorId);
  }
  if (operand.type === "value") {
    const value = resolveRuntimeValue(operand.value, runtimeParams);
    if (value === undefined || value === null || value === "") return valueMissing;
    if (typeof value === "boolean") return booleanLabels ? (value ? "참" : "거짓") : String(value);
    return String(value);
  }
  if (operand.type === "fundamental") {
    return options.descriptiveFields
      ? String(operand.fundamentalField ?? "펀더멘털")
      : String(operand.fundamentalField ?? emptyFallback);
  }
  if (operand.type === "session") {
    return options.descriptiveFields
      ? `당일 ${operand.sessionField ?? "고가"}`
      : String(operand.sessionField ?? emptyFallback);
  }
  if (operand.type === "event") {
    return options.descriptiveFields
      ? String(operand.eventField ?? "체결")
      : String(operand.eventField ?? emptyFallback);
  }
  if (operand.type === "calendar") {
    return options.calendarLabel ?? (options.descriptiveFields ? "거래 요일" : emptyFallback);
  }
  return emptyFallback;
}
